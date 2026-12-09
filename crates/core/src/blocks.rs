//! Remembers unpacked pieces of a file. Several workers asking for the same piece unpack it only once.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Cell = Arc<Mutex<Option<Arc<Vec<u8>>>>>;
#[derive(Default)]
struct State { map: HashMap<usize, (Cell, u64)>, bytes: usize, clock: u64, sizes: HashMap<usize, usize> }
pub struct Blocks { s: Mutex<State>, cap: usize }

impl Blocks {
    pub fn new(cap: usize) -> Blocks { Blocks { s: Mutex::default(), cap } }
    pub fn get(&self, i: usize, make: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Arc<Vec<u8>>, String> {
        let cell = {
            let mut s = self.s.lock().unwrap();
            s.clock += 1;
            let c = s.clock;
            let e = s.map.entry(i).or_insert_with(|| (Cell::default(), c));
            e.1 = c;
            e.0.clone()
        };
        let mut g = cell.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = &*g { return Ok(v.clone()); }
        let v = match make() { Ok(v) => Arc::new(v), Err(e) => { drop(g); self.s.lock().unwrap().map.remove(&i); return Err(e); } };
        *g = Some(v.clone());
        drop(g);
        let mut s = self.s.lock().unwrap();
        // The piece may have been thrown out while it was being made. Then nobody counts it.
        if s.map.get(&i).is_some_and(|e| Arc::ptr_eq(&e.0, &cell)) && s.sizes.insert(i, v.len()).is_none() { s.bytes += v.len(); }
        while s.bytes > self.cap && s.sizes.len() > 1 {
            let Some((&k, _)) = s.sizes.keys().map(|k| (k, s.map.get(k).map_or(0, |e| e.1))).min_by_key(|x| x.1) else { break };
            if k == i { break; }
            s.bytes -= s.sizes.remove(&k).unwrap_or(0);
            s.map.remove(&k);
        }
        Ok(v)
    }
    pub fn clear(&self) { *self.s.lock().unwrap() = State::default(); }
}
