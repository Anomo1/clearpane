//! A baseline JPEG as a picture that can be read anywhere.
use crate::jpeg::{self, DcPlanes, Header, Index, IndexJob};
use crate::open::each;
use crate::pyramid::{Doc, Picture, Work, TILE};
use crate::source::Source;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;

pub struct JpegPicture { pub hd: Header, pub src: Box<dyn Source>, pub idx: OnceLock<Index> }

impl Picture for JpegPicture {
    fn size(&self) -> (usize, usize) { (self.hd.w, self.hd.h) }
    fn read(&self, x: usize, y: usize, w: usize, h: usize, out: &mut [u8], stride: usize, work: &mut Work) -> Result<bool, String> {
        let idx = self.idx.get().ok_or("not indexed yet")?;
        jpeg::decode_region(&self.hd, idx, &*self.src, x, y, w, h, out, stride, &mut work.jpeg).map_err(|e| e.to_string())
    }
    fn save_index(&self) -> Option<Vec<u8>> { self.idx.get().map(|i| i.save()) }
    fn load_index(&self, d: &[u8]) -> bool { Index::load(&self.hd, d).is_some_and(|i| self.idx.set(i).is_ok()) }

    /// Walks the file once. The walk gives one average per 8x8 block for free: that is level 3, the first rough picture.
    fn prepare(&self, doc: &Doc, threads: usize, notify: &(dyn Fn() + Sync)) -> Result<(), String> {
        if self.idx.get().is_some() { doc.set_ready(); notify(); return Ok(()); }
        let hd = &self.hd;
        let rough = doc.levels.len() > 3 && !doc.complete();
        if rough && doc.huge && doc.levels.len() > 4 && doc.slow.load(Ordering::Relaxed) && hd.ri > 0 && hd.ri.is_multiple_of(hd.mcus_x) { self.sample(doc, notify); }
        let mut dc = DcPlanes::new(hd);
        let total = hd.mcus_x * hd.mcus_y;
        let per: usize = hd.comps.iter().map(|c| c.h * c.v).sum();
        let mut next_row = 0usize;
        let mut on_dc = |first: usize, d: &[i16], add: [i16; 3]| {
            let done = first + d.len() / per;
            doc.progress.store((done as u64 * 1000 / total as u64) as u32, Ordering::Relaxed);
            if !rough { return; }
            dc.put(hd, first, d, add);
            let l = &doc.levels[3];
            let rows = if done >= total { l.h } else { done / hd.mcus_x * hd.vmax };
            while next_row < l.ty && ((next_row + 1) * TILE).min(l.h) <= rows {
                let ty = next_row;
                let dc = &dc;
                each(threads, l.tx, &|tx| {
                    let (w, h) = l.tile_size(tx, ty);
                    doc.put(3, tx, ty, dc.rgba(hd, tx * TILE, ty * TILE, w, h), false);
                });
                for li in 4..doc.levels.len() { each(threads, doc.levels[li].tx, &|tx| doc.rebuild_rough(li, tx, ty >> (li - 3))); }
                next_row += 1;
                notify();
            }
        };
        // Small pieces for small files, so that every core gets some.
        let chunk = ((hd.scan_end - hd.scan_start) as usize / (threads * 4)).clamp(64 << 10, 1 << 20);
        let idx = jpeg::build_index(hd, &*self.src, &mut IndexJob { threads, chunk, cancel: &doc.cancel, on_dc: &mut on_dc }).map_err(|e| e.to_string())?;
        if idx.damaged { doc.damaged.store(true, Ordering::Relaxed); }
        let _ = self.idx.set(idx);
        doc.set_ready();
        notify();
        Ok(())
    }
}

impl JpegPicture {
    /// On slow drives: a few rows spread over the whole height, long before the walk gets there.
    fn sample(&self, doc: &Doc, notify: &(dyn Fn() + Sync)) {
        let hd = &self.hd;
        let li = doc.levels.iter().position(|l| l.w.max(l.h) <= TILE).unwrap_or(doc.top()).max(4);
        let (lw, lh) = (doc.levels[li].w, doc.levels[li].h);
        let mut out = vec![0u8; lw * lh * 4];
        const ROWS: usize = 48;
        let len = hd.scan_end - hd.scan_start;
        let per_row = len / (hd.mcus_y as u64).max(1);
        for k in 0..ROWS {
            if doc.cancel.load(Ordering::Relaxed) { return; }
            // 0, 24, 12, 36, ... so the whole height is covered early
            let i = (k * 24 + [0, 12, 6, 18, 3, 15, 9, 21][(k / 2) % 8] + k / 16) % ROWS;
            let y = (2 * i + 1) * hd.mcus_y / (2 * ROWS);
            let at = hd.scan_start + len * (2 * i as u64 + 1) / (2 * ROWS as u64);
            let Ok(d) = self.src.read_vec(at, (per_row * 3 + 65536).min(8 << 20) as usize) else { return };
            let Some((rgba, w)) = jpeg::one_row(hd, &d) else { continue };
            let f = (1usize << li) / 8;
            let mut line = vec![0u8; lw * 4];
            crate::pyramid::shrink_row(&rgba, w, f, &mut line);
            let (a, b) = (i * lh / ROWS, ((i + 1) * lh / ROWS).max(i * lh / ROWS + 1).min(lh));
            let _ = y;
            for r in a..b { out[r * lw * 4..][..lw * 4].copy_from_slice(&line); }
            if k % 4 == 3 {
                doc.put(li, 0, 0, out.clone(), false);
                for l in li + 1..doc.levels.len() { doc.rebuild_rough(l, 0, 0); }
                notify();
            }
        }
    }
}
