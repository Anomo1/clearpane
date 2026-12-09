//! Prints the catalogue addresses for the three Fornax A test pixels and Iota Orionis in the Orion Nebula (used by tools/sky_fixtures.py). Mirrors are separated by |.
use cp_core::sky::cat::ALL;
fn main() {
    for (i, (ra, de)) in [(50.909769, -36.902342), (50.244890, -37.450003), (50.793505, -37.266159), (83.858110, -5.909923)].into_iter().enumerate() {
        for a in ALL { println!("case{}_{} {}", i + 1, a.key(), a.urls(ra, de).join("|")); }
    }
}
