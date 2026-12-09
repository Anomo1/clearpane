//! skyget <ask key> <ra> <dec>: one catalogue question through WinHTTP, each address in turn: the end of the raw answer and the parsed rows.
use cp_core::sky::cat::ALL;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ask = ALL.into_iter().find(|x| x.key() == a[1]).unwrap();
    let (ra, de): (f64, f64) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    for u in ask.urls(ra, de) {
        match cp_core::sky::net::get(&u, std::time::Duration::from_secs(20)) {
            Ok((s, t)) => { println!("{s} {} bytes\n{}", t.len(), &t[t.len().saturating_sub(700)..]); println!("parsed: {:?}", ask.parse(&t).map(|r| r.len())); }
            Err(e) => println!("ERR {e}"),
        }
    }
}
