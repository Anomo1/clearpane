//! What can be done to films and sound, and how that is said to ffmpeg. Nothing is run here.
use crate::recipe::{Recipe, Size};
use crate::tone::Tone;
use serde::{Deserialize, Serialize};

/// A stretch of the file, from where the one before ends.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part { pub to: f64, pub keep: bool }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cut {
    /// Empty: everything stays. Otherwise the last one ends where the file ends.
    pub parts: Vec<Part>,
    pub speed: f64,
    /// Voices keep their height at another speed.
    pub same_pitch: bool,
    /// percent
    pub volume: f64,
    pub mute: bool,
    /// seconds at the start and the end of the result
    pub fade: (f64, f64),
    /// as loud as other things on the web
    pub level: bool,
}
impl Default for Cut { fn default() -> Self { Cut { parts: vec![], speed: 1.0, same_pitch: true, volume: 100.0, mute: false, fade: (0.0, 0.0), level: false } } }
/// Shorter parts cannot be grabbed and make no sense.
pub const SHORT: f64 = 0.05;

impl Cut {
    /// All parts: from, to, kept.
    pub fn all(&self, dur: f64) -> Vec<(f64, f64, bool)> {
        if self.parts.is_empty() { return vec![(0.0, dur, true)]; }
        let mut a = 0.0;
        self.parts.iter().map(|p| { let r = (a, p.to.min(dur), p.keep); a = p.to; r }).collect()
    }
    /// What stays, joined where nothing is missing between.
    pub fn kept(&self, dur: f64) -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = vec![];
        for (a, b, k) in self.all(dur) { if k && b > a { match v.last_mut() { Some(l) if l.1 == a => l.1 = b, _ => v.push((a, b)) } } }
        v
    }
    /// Length of the result before the speed is changed.
    pub fn stays(&self, dur: f64) -> f64 { self.kept(dur).iter().map(|k| k.1 - k.0).sum() }
    pub fn length(&self, dur: f64) -> f64 { self.stays(dur) / self.speed }
    pub fn part_at(&self, t: f64, dur: f64) -> usize { let v = self.all(dur); v.iter().position(|p| t < p.1).unwrap_or(v.len() - 1) }
    fn set(&mut self, v: Vec<(f64, f64, bool)>) { self.parts = v.iter().filter(|p| p.1 > p.0).map(|p| Part { to: p.1, keep: p.2 }).collect(); if self.parts.len() == 1 && self.parts[0].keep { self.parts.clear(); } }
    /// False when there is already an edge or the end of the file.
    pub fn split(&mut self, t: f64, dur: f64) -> bool {
        let mut v = self.all(dur);
        let Some(i) = v.iter().position(|p| t > p.0 + SHORT && t < p.1 - SHORT) else { return false };
        let p = v[i];
        v.splice(i..=i, [(p.0, t, p.2), (t, p.1, p.2)]);
        self.parts = v.iter().map(|p| Part { to: p.1, keep: p.2 }).collect();
        true
    }
    /// Everything before `t` goes, or everything after it.
    pub fn trim(&mut self, t: f64, start: bool, dur: f64) {
        let mut v: Vec<_> = self.all(dur).into_iter().flat_map(|p| if t > p.0 && t < p.1 { vec![(p.0, t, p.2), (t, p.1, p.2)] } else { vec![p] }).collect();
        // The part at the new edge stays, also if it was taken out before.
        let mut back = None;
        for (i, p) in v.iter_mut().enumerate() { if if start { p.1 <= t } else { p.0 >= t } { p.2 = false; } else if if start { p.0 == t } else { p.1 == t } { if !p.2 { back = Some(i); } p.2 = true; } }
        if !v.iter().any(|p| p.2) { return; }
        // It joins its neighbour instead of leaving a split nobody made.
        if let Some(i) = back { let (a, b) = if start { (i, i + 1) } else { (i.wrapping_sub(1), i) }; if a < v.len() && b < v.len() && v[a].2 && v[b].2 { v[a].1 = v[b].1; v.remove(b); } }
        let mut o: Vec<(f64, f64, bool)> = vec![];
        for p in v { match o.last_mut() { Some(l) if !l.2 && !p.2 => l.1 = p.1, _ => o.push(p) } }
        self.set(o);
    }
    /// Takes a part out or puts it back. The last one always stays.
    pub fn toggle(&mut self, i: usize, dur: f64) -> bool {
        let v = self.all(dur);
        let Some(p) = v.get(i) else { return false };
        if p.2 && v.iter().filter(|p| p.2).count() == 1 { return false; }
        if self.parts.is_empty() { return false; }
        self.parts[i].keep ^= true;
        if self.parts.iter().all(|p| p.keep) && self.parts.len() == 1 { self.parts.clear(); }
        true
    }
    /// The edge after part `i` moves, at most to its neighbours.
    pub fn edge(&mut self, i: usize, t: f64, dur: f64) { let v = self.all(dur); if i + 1 < v.len() { self.parts[i].to = t.clamp(v[i].0 + SHORT, (v[i + 1].1 - SHORT).max(v[i].0 + SHORT)); } }
    /// An edge is dragged from `from` to `t`. It can be between two parts or at the end of the file. `start`: a kept part begins there.
    pub fn pull(&mut self, from: f64, start: bool, t: f64, dur: f64) {
        let mut v = self.all(dur);
        let n = v.len() - 1;
        let room = |p: &(f64, f64, bool)| if p.2 { SHORT } else { 0.0 };
        if let Some(i) = (0..n).find(|i| v[*i].1 == from) {
            let (lo, hi) = (v[i].0 + room(&v[i]), v[i + 1].1 - room(&v[i + 1]));
            let t = t.clamp(lo, hi.max(lo));
            (v[i].1, v[i + 1].0) = (t, t);
        } else if start { let t = t.clamp(0.0, (v[0].1 - SHORT).max(0.0)); v[0].0 = t; v.insert(0, (0.0, t, false)); } else { let t = t.clamp((v[n].0 + SHORT).min(dur), dur); v[n].1 = t; v.push((t, dur, false)); }
        self.set(v);
    }
    /// While it plays: where to go when `t` was taken out. None at the end.
    pub fn onward(&self, t: f64, dur: f64) -> Option<f64> { for (a, b) in self.kept(dur) { if t < a { return Some(a); } if t < b - 0.001 { return Some(t); } } None }
}

/// What the file is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub dur: f64,
    /// as shown
    pub w: usize, pub h: usize,
    pub fps: f64,
    /// numbers of the streams in the file
    pub video: Option<i64>, pub sound: Option<i64>,
    pub vcodec: String, pub acodec: String,
    pub rate: u32,
    pub matrix: String,
    pub hdr: bool,
    /// A song: the picture in it is its cover.
    pub song: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out { Mp4, Gif, Png, M4a, Mp3, Wav, Flac, Opus }
impl Out {
    pub fn ext(self) -> &'static str { match self { Out::Mp4 => "mp4", Out::Gif => "gif", Out::Png => "png", Out::M4a => "m4a", Out::Mp3 => "mp3", Out::Wav => "wav", Out::Flac => "flac", Out::Opus => "opus" } }
    pub fn by_ext(e: &str) -> Option<Out> { Some(match e { "mp4" | "m4v" | "mov" => Out::Mp4, "gif" => Out::Gif, "png" => Out::Png, "m4a" | "aac" => Out::M4a, "mp3" => Out::Mp3, "wav" => Out::Wav, "flac" => Out::Flac, "opus" | "ogg" => Out::Opus, _ => return None }) }
    pub fn sound(self) -> bool { !matches!(self, Out::Mp4 | Out::Gif | Out::Png) }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Enc { Nvidia, Intel, Amd, Windows }
pub const ENCODERS: [Enc; 4] = [Enc::Nvidia, Enc::Intel, Enc::Amd, Enc::Windows];
impl Enc {
    pub fn name(self) -> &'static str { match self { Enc::Nvidia => "h264_nvenc", Enc::Intel => "h264_qsv", Enc::Amd => "h264_amf", Enc::Windows => "h264_mf" } }
    /// `rate`: bits a second, or the best quality that makes sense.
    fn args(self, rate: Option<u64>, usual: u64) -> Vec<String> {
        let mut v = vec!["-c:v".to_string(), self.name().into()];
        let s = |v: &mut Vec<String>, a: &[&str]| v.extend(a.iter().map(|a| a.to_string()));
        match (self, rate) {
            (Enc::Nvidia, None) => s(&mut v, &["-preset", "p5", "-rc", "vbr", "-cq", "20", "-b:v", "0"]),
            (Enc::Nvidia, Some(_)) => s(&mut v, &["-preset", "p6", "-rc", "vbr", "-multipass", "fullres"]),
            (Enc::Intel, None) => s(&mut v, &["-global_quality", "20", "-preset", "medium"]),
            (Enc::Amd, None) => s(&mut v, &["-quality", "quality", "-rc", "cqp", "-qp_i", "19", "-qp_p", "21"]),
            (Enc::Windows, None) => { s(&mut v, &["-b:v"]); v.push(usual.to_string()); }
            _ => {}
        }
        if let Some(r) = rate { v.extend(["-b:v".into(), r.to_string(), "-maxrate".into(), (r * 3 / 2).to_string(), "-bufsize".into(), (r * 2).to_string()]); }
        v
    }
}
fn n(v: f64) -> String { let s = format!("{v:.6}"); s.trim_end_matches('0').trim_end_matches('.').to_string() }
fn even(v: f64) -> usize { ((v / 2.0).round() as usize * 2).max(2) }

/// The kinds of files that are read, made from `ffmpeg -demuxers`. Lists of other files (concat, HLS, DASH), devices and the network are not among them: they could put any film of this computer into the result.
pub const FORMATS: &str = "3dostr,4xm,aa,aac,aax,ac3,ac4,ace,acm,act,adp,ads,adx,aea,afc,aiff,aix,alp,amr,amrnb,amrwb,anm,apac,apc,ape,apm,aptx,aptx_hd,apv,aqtitle,argo_asf,argo_brp,argo_cvg,asf,ass,ast,au,av1,avi,avr,avs,avs2,avs3,bethsoftvid,bfi,bfstm,bink,binka,bit,bmv,boa,bonk,brstm,c93,caf,cavsvideo,cdg,cdxl,cine,codec2,daud,dcstr,derf,dfa,dfpwm,dhav,dirac,dnxhd,dsf,dsicin,dss,dts,dtshd,dv,dvbsub,dvbtxt,dxa,ea,ea_cdata,eac3,epaf,evc,film_cpk,filmstrip,flac,flic,flv,frm,fsb,fwse,g722,g723_1,g726,g726le,g728,g729,gdv,genh,gsm,gxf,h261,h263,h264,hca,hcom,hevc,hnm,hxvs,iamf,idcin,iff,ifv,ilbc,ingenient,ipmovie,ipu,ircam,iss,iv8,ivf,ivr,jacosub,jv,kux,kvag,laf,lc3,lcevc,libmodplug,libopenmpt,live_flv,lmlm4,loas,lrc,luodat,lvf,lxf,m4v,matroska,mca,mcc,mgsts,microdvd,mjpeg,mjpeg_2000,mlp,mlv,mm,mmf,mods,moflex,mov,mp3,mpc,mpc8,mpeg,mpegts,mpegtsraw,mpegvideo,mpjpeg,mpl2,mpsub,msf,msp,mtaf,mtv,musx,mv,mvi,mvr,mxf,mxg,nc,nistsphere,nsp,nsv,nut,nuv,obu,ogg,oma,osq,paf,pjs,pmp,pp_bnk,psxstr,pva,pvf,qcp,qoa,r3d,rcwt,realtext,redspark,rka,rl2,rm,roq,rpl,rsd,rso,s337m,sacd,sami,sbc,scc,scd,sdns,sdr2,sds,sdx,ser,sga,shn,siff,simbiosis_imx,sln,smjpeg,smk,smush,sol,sox,spdif,srt,stl,subviewer,subviewer1,sup,svag,svs,swf,tak,tedcaptions,thp,tiertexseq,tmv,truehd,tta,ty,usm,vag,vc1,vc1test,vividas,vivo,vmd,vobsub,voc,vpk,vplayer,vqf,vvc,w64,wady,wav,wavarc,wc3movie,webvtt,wsaud,wsd,wsvqa,wtv,wv,wve,xa,xmd,xmv,xvag,xwma,yop,yuv4mpegpipe";
fn open(src: &str) -> Vec<String> { ["-protocol_whitelist", "file", "-format_whitelist", FORMATS, "-i", src].map(|s| s.to_string()).to_vec() }
fn ending(p: &str) -> String { p.rsplit('.').next().unwrap_or("").to_lowercase() }
/// Is it really a film or a song, and not a list?
pub fn check_args(src: &str) -> Vec<String> { [open(src), ["-map", "0:v?", "-map", "0:a?", "-c", "copy", "-t", "0.1", "-f", "null", "-"].map(|s| s.to_string()).to_vec()].concat() }
/// An even number of pictures a second. Films from phones and screen recordings have none, they get enough.
fn steady(fps: f64) -> String {
    const USUAL: [(f64, &str); 16] = [(10.0, "10"), (12.0, "12"), (12.5, "25/2"), (15.0, "15"), (20.0, "20"), (24000.0 / 1001.0, "24000/1001"), (24.0, "24"), (25.0, "25"), (30000.0 / 1001.0, "30000/1001"), (30.0, "30"), (48.0, "48"), (50.0, "50"), (60000.0 / 1001.0, "60000/1001"), (60.0, "60"), (120.0, "120"), (240.0, "240")];
    if !(0.5..400.0).contains(&fps) { return "30".into(); }
    let k = USUAL.iter().min_by(|a, b| (a.0 - fps).abs().total_cmp(&(b.0 - fps).abs())).unwrap();
    if (k.0 - fps).abs() < fps * 0.005 { k.1.into() } else if fps > 60.0 { n(fps) } else { "60".into() }
}
/// Uncompressed sound as fine as it came.
fn pcm(from: &str) -> &'static str { if from.contains("f64") { "pcm_f64le" } else if from.contains("f32") { "pcm_f32le" } else if from.contains("s32") { "pcm_s32le" } else if from.contains("s24") || matches!(from, "flac" | "alac" | "ape" | "wavpack" | "tta") { "pcm_s24le" } else { "pcm_s16le" } }
const COVER: [&str; 6] = ["-map", "0:disp:attached_pic?", "-c:v", "copy", "-disposition:v", "attached_pic"];

/// One export. All paths in the filters are names in the working folder, because ffmpeg's quoting and Windows paths do not get along.
pub struct Plan<'a> {
    pub src: &'a str, pub dst: &'a str,
    pub facts: &'a Facts, pub recipe: &'a Recipe, pub out: Out,
    pub enc: Enc, pub hardware: bool,
    /// the moment of a single picture
    pub at: f64,
    /// Leave out title, date, place.
    pub strip: bool,
    /// how many bits the film and the sound may take a second, and how much smaller the picture is made for that
    pub rate: Option<u64>, pub sound_rate: u32, pub shrink: f64,
    /// what the loudness measurement said
    pub loud: Option<Loud>,
    /// Take the cover of a song along.
    pub cover: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loud { pub i: f64, pub tp: f64, pub lra: f64, pub thresh: f64, pub offset: f64 }
pub const CUBE: &str = "look.cube";
pub const PALETTE: &str = "palette.png";

impl Plan<'_> {
    fn colours(&self) -> bool { let t = Tone::new(self.recipe); !t.plain }
    /// Size of the finished film.
    pub fn size(&self) -> (usize, usize) {
        let (w, h) = self.recipe.out_size(self.facts.w as f64, self.facts.h as f64);
        let k = self.shrink * if self.out == Out::Gif { (640.0 / w.max(h) as f64).min(1.0) } else { 1.0 };
        if self.out == Out::Png { return (w, h); }
        (even(w as f64 * k), even(h as f64 * k))
    }
    pub fn fps(&self) -> f64 { let f = if self.facts.fps > 0.5 && self.facts.fps < 400.0 { self.facts.fps } else { 30.0 }; if self.out == Out::Gif { f.min(if self.shrink < 0.75 { 10.0 } else { 15.0 }) } else { f } }
    /// What a good film of this size needs.
    fn usual(&self) -> u64 { let (w, h) = self.size(); ((w * h) as f64 * self.fps().min(60.0) * 0.11).max(800_000.0) as u64 }
    fn picture(&self) -> String {
        let (f, r) = (self.facts, self.recipe);
        let mut v: Vec<String> = vec![];
        let m = if f.matrix.contains("2020") { "bt2020nc" } else if f.matrix.contains("601") || f.matrix.contains("170") || f.matrix.contains("470") { "smpte170m" } else { "bt709" };
        if f.hdr { v.push("zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=mobius:param=0.3:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv444p".into()); }
        let m = if f.hdr { "bt709" } else { m };
        // Pixels that are not square become square here, everything after counts in what people see.
        v.push(format!("scale={}:{}:flags=bicubic,setsar=1", f.w, f.h));
        if r.flip { v.push("hflip".into()); }
        match r.turn % 4 { 1 => v.push("transpose=clock".into()), 2 => v.push("hflip,vflip".into()), 3 => v.push("transpose=cclock".into()), _ => {} }
        let (tw, th) = r.turned(f.w as f64, f.h as f64);
        let c = r.crop(f.w as f64, f.h as f64);
        if c.w < tw || c.h < th { v.push(format!("crop={}:{}:{}:{}:exact=1", c.w as usize, c.h as usize, (c.x - c.w / 2.0 + tw / 2.0).round().max(0.0) as usize, (c.y - c.h / 2.0 + th / 2.0).round().max(0.0) as usize)); }
        let (w, h) = self.size();
        let cm = match m { "smpte170m" => "bt601", "bt2020nc" => "bt2020", m => m };
        if self.colours() { v.push(format!("scale=in_color_matrix={cm}:flags=bicubic+accurate_rnd+full_chroma_int,format=gbrp,lut3d=file={CUBE}:interp=tetrahedral")); }
        if self.out == Out::Png { v.push(format!("scale={w}:{h}:in_color_matrix={cm}:flags=lanczos+accurate_rnd+full_chroma_int,format=rgb24,sidedata=mode=delete")); return v.join(","); }
        if r.cut.speed != 1.0 { v.push(format!("setpts=PTS/{}", n(r.cut.speed))); }
        if r.cut.speed > 1.0 || self.out == Out::Gif { v.push(format!("fps={}", n(self.fps()))); }
        if self.out == Out::Gif { v.push(format!("scale={w}:{h}:in_color_matrix={cm}:flags=lanczos")); } else { v.push(format!("scale={w}:{h}:out_color_matrix={cm}:out_range=tv:flags=lanczos,format=yuv420p,setparams=color_primaries={}:color_trc={}:colorspace={m}", if m == "bt2020nc" { "bt2020" } else { m }, if m == "smpte170m" { "smpte170m" } else { "bt709" })); }
        v.join(",")
    }
    fn hearing(&self, measure: bool) -> String {
        let (f, c) = (self.facts, &self.recipe.cut);
        let rate = if f.rate > 0 { f.rate } else { 48000 };
        let mut v: Vec<String> = vec![];
        if c.volume != 100.0 { v.push(format!("volume={}", n(c.volume / 100.0))); }
        if c.speed != 1.0 {
            if c.same_pitch { let mut s = c.speed; while s < 0.5 { v.push("atempo=0.5".into()); s /= 0.5; } v.push(format!("atempo={}", n(s))); } else { v.push(format!("asetrate={},aresample={rate}", (rate as f64 * c.speed).round())); }
        }
        if c.level {
            let t = "loudnorm=I=-16:TP=-1.5:LRA=11";
            if measure { v.push(format!("{t}:print_format=json")); return v.join(","); }
            match self.loud { Some(l) => v.push(format!("{t}:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true,aresample={rate}", n(l.i), n(l.tp), n(l.lra), n(l.thresh), n(l.offset))), None => v.push(format!("{t},aresample={rate}")) }
        }
        let l = c.length(f.dur);
        let (a, b) = (c.fade.0.min(l), c.fade.1.min(l));
        if a > 0.0 { v.push(format!("afade=t=in:st=0:d={}", n(a))); }
        if b > 0.0 { v.push(format!("afade=t=out:st={}:d={}", n((l - b).max(0.0)), n(b))); }
        if v.is_empty() { "anull".into() } else { v.join(",") }
    }
    fn has_sound(&self) -> bool { self.facts.sound.is_some() && !self.recipe.cut.mute }
    /// The parts that stay as inputs, then one picture [v] and one sound [a].
    fn source(&self, pic: bool, sound: bool, measure: bool) -> (Vec<String>, String) {
        let kept = self.recipe.cut.kept(self.facts.dur);
        let (mut a, mut g) = (vec![], String::new());
        let (v, s) = (self.facts.video.unwrap_or(0), self.facts.sound.unwrap_or(0));
        // Picture and sound of a part start and end together, also when the sound begins late or a picture stands for seconds. So the reading starts at the key picture before, and everything before the cut only says what is seen there.
        let joined = pic && (kept.len() > 1 || kept[0].0 > 0.0);
        if joined {
            let rate = steady(self.facts.fps);
            for (i, (x, y)) in kept.iter().enumerate() {
                if self.hardware { a.extend(["-hwaccel".into(), "auto".into()]); }
                a.extend(["-noaccurate_seek".into(), "-ss".into(), n(*x)]);
                a.extend(open(self.src));
                // The last part is not filled up: when the file ends too early, that has to be seen.
                let (d, last) = (n(y - x), i + 1 == kept.len());
                g += &format!("[{i}:{v}]fps={rate}:start_time=0,{}trim=duration={d}[v{i}];", if last { "" } else { "tpad=stop=-1:stop_mode=clone," });
                if sound { g += &format!("[{i}:{s}]aresample=async=1:first_pts=0,{}atrim=duration={d}[a{i}];", if last { "" } else { "apad," }); }
            }
        } else { for (x, y) in &kept {
            if self.hardware && pic { a.extend(["-hwaccel".into(), "auto".into()]); }
            if *x > 0.0 { a.extend(["-ss".into(), n(*x)]); }
            if *y < self.facts.dur - 0.0005 { a.extend(["-t".into(), n(y - x)]); }
            a.extend(open(self.src));
        } }
        let many = joined || kept.len() > 1;
        if many {
            if !joined { for i in 0..kept.len() { g += &format!("[{i}:{s}]asetpts=PTS-STARTPTS[a{i}];"); } }
            for i in 0..kept.len() { if pic { g += &format!("[v{i}]"); } if sound { g += &format!("[a{i}]"); } }
            g += &format!("concat=n={}:v={}:a={}{}{};", kept.len(), pic as u8, sound as u8, if pic { "[cv]" } else { "" }, if sound { "[ca]" } else { "" });
        }
        if pic { g += &format!("{}{}[v]", if many { "[cv]".into() } else { format!("[0:{v}]") }, self.picture()); }
        if pic && sound { g += ";"; }
        if sound { g += &format!("{}{}[a]", if many { "[ca]".into() } else { format!("[0:{s}]") }, self.hearing(measure)); }
        (a, g)
    }
    /// Ogg files keep title and artist with the sound.
    fn words(&self) -> Vec<String> { vec!["-map_metadata".into(), if self.strip { "-1".into() } else if matches!(ending(self.src).as_str(), "ogg" | "oga" | "opus") { format!("0:s:{}", self.facts.sound.unwrap_or(0)) } else { "0".into() }, "-map_chapters".into(), "-1".into()] }
    /// A run before the real one: the loudness, or the colours of a GIF.
    pub fn first(&self) -> Option<Vec<String>> {
        let end = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if self.out == Out::Gif { let (mut a, g) = self.source(true, false, false); a.extend(["-filter_complex".into(), format!("{};[v]palettegen=stats_mode=diff[p]", g), "-map".into(), "[p]".into()]); a.extend(end(&["-frames:v", "1", "-update", "1", PALETTE])); return Some(a); }
        if self.recipe.cut.level && self.has_sound() && self.out != Out::Png { let (mut a, g) = self.source(false, true, true); a.extend(["-filter_complex".into(), g, "-map".into(), "[a]".into()]); a.extend(end(&["-f", "null", "-"])); return Some(a); }
        None
    }
    pub fn args(&self) -> Vec<String> {
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if self.out == Out::Png { return [vec!["-noaccurate_seek".into(), "-ss".into(), n(self.at)], open(self.src), vec!["-map".into(), format!("0:{}", self.facts.video.unwrap_or(0)), "-vf".into(), format!("fps={}:start_time=0,{}", steady(self.facts.fps), self.picture())], s(&["-frames:v", "1", "-update", "1", "-map_metadata", "-1", self.dst])].concat(); }
        if self.out == Out::Gif { let (mut a, g) = self.source(true, false, false); a.extend(s(&["-i", PALETTE])); let i = self.recipe.cut.kept(self.facts.dur).len(); a.extend(["-filter_complex".into(), format!("{g};[v][{i}:v]paletteuse=dither=sierra2_4a:diff_mode=rectangle[o]")]); a.extend(s(&["-map", "[o]", "-loop", "0", self.dst])); return a; }
        let film = !self.out.sound();
        let sound = self.has_sound();
        let (mut a, g) = self.source(film, sound, false);
        a.extend(["-filter_complex".into(), g]);
        if film { a.extend(s(&["-map", "[v]"])); a.extend(self.enc.args(self.rate, self.usual())); }
        if sound {
            a.extend(s(&["-map", "[a]"]));
            let b = format!("{}k", self.sound_rate.max(32));
            a.extend(match self.out { Out::Wav => s(&["-c:a", pcm(&self.facts.acodec), "-rf64", "auto"]), Out::Flac => s(&["-c:a", "flac"]), Out::Mp3 => s(&["-c:a", "libmp3lame", "-b:a", &b]), Out::Opus => s(&["-c:a", "libopus", "-b:a", &b]), _ => s(&["-c:a", "aac", "-b:a", &b]) });
        }
        if self.cover && takes_cover(self.facts, self.out, self.strip) { a.extend(s(&COVER)); }
        a.extend(self.words());
        if matches!(self.out, Out::Mp4 | Out::M4a) { a.extend(s(&["-movflags", "+faststart"])); }
        a.push(self.dst.into());
        a
    }
}

fn takes_cover(f: &Facts, out: Out, strip: bool) -> bool { f.song && !strip && matches!(out, Out::Mp3 | Out::M4a | Out::Flac) }
/// Could the parts simply be copied? Only when nothing but their place in time changes.
pub fn can_copy(r: &Recipe, f: &Facts, out: Out, ext: &str, strip: bool) -> bool {
    let plain = { let mut q = r.clone(); q.cut = Cut { parts: vec![], ..Cut::default() }; !q.changed() && { let mut c = r.cut.clone(); c.parts.clear(); c == Cut::default() } };
    // The same kind of file, or sound that fits into the wanted one.
    plain && match out {
        // Cameras hide date and place between the pictures too. Only where that can be taken out, a copy is clean.
        Out::Mp4 => f.video.is_some() && matches!(ext, "mp4" | "m4v" | "mov" | "mkv" | "webm") && (!strip || matches!(f.vcodec.as_str(), "h264" | "vp8" | "vp9")),
        Out::M4a => f.acodec == "aac" || f.acodec == "alac",
        Out::Mp3 => f.acodec == "mp3",
        Out::Flac => f.acodec == "flac" && r.cut.parts.is_empty(),
        Out::Opus => f.acodec == "opus",
        _ => false,
    }
}
/// Asks for the picture a copy would really start with.
pub fn key_args(src: &str, t: f64, video: i64) -> Vec<String> { [vec!["-ss".into(), n(t)], open(src), vec!["-map".into(), format!("0:{video}")], ["-c", "copy", "-copyts", "-start_at_zero", "-frames:v", "1", "-f", "framecrc", "-"].map(|s| s.to_string()).to_vec()].concat() }
/// Reads the answer to that: seconds.
pub fn key_answer(s: &str) -> Option<f64> {
    let tb = s.lines().find_map(|l| l.strip_prefix("#tb 0: "))?;
    let (a, b) = tb.trim().split_once('/')?;
    let l = s.lines().find(|l| !l.starts_with('#') && l.contains(','))?;
    let pts: f64 = l.split(',').nth(2)?.trim().parse().ok()?;
    Some(pts * a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)
}
/// Copies without working anything out again. `kept` starts at key pictures. With several parts, and in kinds of files where ffmpeg jumps too far back, the second answer is the text of the file "parts.txt".
pub fn copy_args(src: &str, dst: &str, f: &Facts, kept: &[(f64, f64)], out: Out, strip: bool, cover: bool) -> (Vec<String>, Option<String>) {
    let mut a: Vec<String> = vec![];
    let mut list = None;
    let film = f.video.is_some() && !out.sound();
    let far = film && !matches!(ending(src).as_str(), "mp4" | "m4v" | "mov");
    if let ([(x, y)], true) = (kept, !far || kept[0].0 <= 0.0) {
        if *x > 0.0 { a.extend(["-ss".into(), n(x + if film { 0.002 } else { 0.0 })]); }
        if *y < f.dur - 0.0005 { a.extend(["-t".into(), n(y - x)]); }
        a.extend(open(src));
    } else {
        let p = src.replace('\'', "'\\''");
        list = Some(format!("ffconcat version 1.0\n{}", kept.iter().map(|(x, y)| format!("file '{p}'\ninpoint {}\noutpoint {}\n", n(*x), n(*y))).collect::<String>()));
        a.extend(["-protocol_whitelist", "file", "-format_whitelist", &format!("{FORMATS},concat"), "-f", "concat", "-safe", "0", "-i", "parts.txt"].map(|s| s.to_string()));
        // for the title and the cover, the list has none
        a.extend(open(src));
    }
    let whole = if list.is_some() { "1" } else { "0" };
    if out.sound() { a.extend(["-map".into(), format!("0:{}", f.sound.unwrap_or(0))]); } else { for m in if strip { &["0:v:0", "0:a?"][..] } else { &["0:v:0", "0:a?", "0:s?"] } { a.extend(["-map".into(), m.to_string()]); } }
    if cover && takes_cover(f, out, strip) { a.extend(COVER.map(|s| if s.starts_with("0:") { s.replacen('0', whole, 1) } else { s.to_string() })); }
    a.extend(["-c", "copy", "-avoid_negative_ts", "make_zero", "-map_metadata", if strip { "-1" } else { whole }, "-map_chapters", "-1"].map(|s| s.to_string()));
    // Subtitles of drones and the notes between H.264 pictures can hold date and place.
    if strip && film && f.vcodec == "h264" { a.extend(["-bsf:v", "filter_units=remove_types=6"].map(|s| s.to_string())); }
    if matches!(ending(dst).as_str(), "mp4" | "m4a" | "mov" | "m4v") { a.extend(["-movflags", "+faststart"].map(|s| s.to_string())); }
    a.push(dst.into());
    (a, list)
}
/// Film, sound (kbit) and how much smaller the picture has to be for so many million bytes. None when it cannot work.
pub fn budget(mb: f64, secs: f64, sound: bool, w: usize, h: usize, fps: f64) -> Option<(u64, u32, f64)> {
    let all = mb * 8e6 * 0.95 / secs.max(0.1);
    let a = if !sound { 0 } else if all > 1.6e6 { 160 } else if all > 6e5 { 96 } else { 48 };
    let v = all - a as f64 * 1000.0;
    if v < 40_000.0 { return None; }
    // Below this a film falls apart into blocks, so it gets fewer pixels instead.
    let k = (v / (w as f64 * h as f64 * fps.clamp(1.0, 60.0) * 0.045)).sqrt().min(1.0);
    Some((v as u64, a, if k > 0.9 { 1.0 } else { k.max(0.1) }))
}
/// The colour changes as a table for ffmpeg and the player.
pub fn cube(r: &Recipe) -> String {
    use std::fmt::Write;
    const N: usize = 33;
    let t = Tone::new(r);
    let mut s = format!("LUT_3D_SIZE {N}\n");
    let v = |i: usize| i as f32 / (N - 1) as f32;
    for b in 0..N { for g in 0..N { for x in 0..N { let p = [v(x), v(g), v(b)]; let y = p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722; let o = if t.plain { p } else { t.apply(p, y, 0.0) }; let _ = writeln!(s, "{:.5} {:.5} {:.5}", o[0].clamp(0.0, 1.0), o[1].clamp(0.0, 1.0), o[2].clamp(0.0, 1.0)); } } }
    s
}
/// Sizes people ask for: the shorter side.
pub fn shorter(r: &Recipe, w: f64, h: f64, s: u32) -> Option<Size> { let (a, b) = r.cropped(w, h); if a.min(b) <= s as usize { None } else if a < b { Some(Size::Width(s)) } else { Some(Size::Height(s)) } }

#[cfg(test)]
mod tests {
    use super::*;
    fn kept(c: &Cut) -> Vec<(f64, f64)> { c.kept(10.0) }
    #[test]
    fn cutting() {
        let mut c = Cut::default();
        assert_eq!(kept(&c), [(0.0, 10.0)]);
        c.trim(2.0, true, 10.0); c.trim(8.0, false, 10.0);
        assert_eq!(kept(&c), [(2.0, 8.0)]);
        assert!(c.split(4.0, 10.0) && c.split(5.0, 10.0) && !c.split(5.01, 10.0) && !c.split(0.0, 10.0));
        assert_eq!(kept(&c), [(2.0, 8.0)]);
        let i = c.part_at(4.5, 10.0);
        assert!(c.toggle(i, 10.0));
        assert_eq!(kept(&c), [(2.0, 4.0), (5.0, 8.0)]);
        assert_eq!((c.onward(0.0, 10.0), c.onward(3.0, 10.0), c.onward(4.2, 10.0), c.onward(9.0, 10.0)), (Some(2.0), Some(3.0), Some(5.0), None));
        assert_eq!((c.stays(10.0), c.length(10.0)), (5.0, 5.0));
        c.edge(i, 5.5, 10.0);
        assert_eq!(kept(&c), [(2.0, 4.0), (5.5, 8.0)]);
        // An edge never passes another one.
        c.edge(i, 99.0, 10.0);
        assert!(kept(&c)[1].0 < 8.0 && kept(&c)[1].1 == 8.0);
        // Dragging the ends in and out again.
        let mut g = Cut::default(); g.pull(0.0, true, 3.0, 10.0); assert_eq!(kept(&g), [(3.0, 10.0)]);
        g.pull(10.0, false, 7.0, 10.0); assert_eq!(kept(&g), [(3.0, 7.0)]);
        g.pull(3.0, true, 99.0, 10.0); assert!(kept(&g)[0].0 < 7.0 && kept(&g)[0].1 == 7.0);
        let s = kept(&g)[0].0; g.pull(s, true, -5.0, 10.0); g.pull(7.0, false, 50.0, 10.0); assert_eq!(g.parts, vec![]);
        // Something always stays.
        let mut d = Cut::default();
        assert!(!d.toggle(0, 10.0));
        d.split(5.0, 10.0); assert!(d.toggle(0, 10.0) && !d.toggle(1, 10.0) && d.toggle(0, 10.0));
        // Trimming again inside what was taken out brings it back.
        let mut e = Cut::default(); e.trim(6.0, true, 10.0); e.trim(3.0, true, 10.0);
        assert_eq!(kept(&e), [(3.0, 10.0)]);
        e.trim(0.0, true, 10.0);
        assert_eq!(e.parts, vec![]);
        for t in [0.0, 10.0] { let mut f = Cut::default(); f.trim(t, true, 10.0); f.trim(t, false, 10.0); assert!(!kept(&f).is_empty()); }
    }
    #[test]
    fn copies_only_what_is_unchanged() {
        let f = Facts { dur: 10.0, w: 100, h: 100, video: Some(0), sound: Some(1), acodec: "aac".into(), ..Default::default() };
        let mut r = Recipe::default();
        r.cut.trim(2.0, true, 10.0);
        assert!(can_copy(&r, &f, Out::Mp4, "mp4", false) && can_copy(&r, &f, Out::M4a, "mp4", true) && !can_copy(&r, &f, Out::Mp3, "mp4", false) && !can_copy(&r, &f, Out::Gif, "mp4", false));
        for (c, w) in [("h264", true), ("hevc", false), ("mjpeg", false)] { assert_eq!(can_copy(&r, &Facts { vcodec: c.into(), ..f.clone() }, Out::Mp4, "mp4", true), w); }
        for (a, b) in [(29.97, "30000/1001"), (30.0, "30"), (25.0, "25"), (41.3, "60"), (0.0, "30"), (144.0, "144")] { assert_eq!(steady(a), b); }
        for c in [|r: &mut Recipe| r.cut.speed = 2.0, |r: &mut Recipe| r.turn = 1, |r: &mut Recipe| r.adjust[0] = 5.0, |r: &mut Recipe| r.cut.mute = true, |r: &mut Recipe| r.under = 5.0] { let mut q = r.clone(); c(&mut q); assert!(!can_copy(&q, &f, Out::Mp4, "mp4", false)); }
        assert_eq!(key_answer("#software: x\n#tb 0: 1/15360\n#media_type 0: video\n0,  -1024,  30720,  512, 9, 0x1"), Some(2.0));
        let (a, l) = copy_args("C:\\it's.mp4", "o.mp4", &f, &[(0.0, 1.0), (2.0, 3.0)], Out::Mp4, false, true);
        assert!(a.contains(&"concat".to_string()) && l.unwrap().contains("it'\\''s.mp4"));
    }
    #[test]
    fn the_budget_fits() {
        for (mb, s) in [(8.0, 30.0), (25.0, 600.0), (10.0, 60.0)] { let (v, a, k) = budget(mb, s, true, 1920, 1080, 30.0).unwrap(); assert!((v as f64 + a as f64 * 1000.0) * s / 8e6 <= mb && k <= 1.0, "{mb}"); }
        assert!(budget(0.1, 600.0, true, 1920, 1080, 30.0).is_none());
    }
}
