//! What sits in the sky at a pixel: AVM tags, the TAN projection, catalogue answers, the rule that picks one, and placing crops.
//! Design: `DesignDocuments/SDD Clearpane Redshift.md`.
pub mod avm;
pub mod cat;
pub mod ident;
pub mod net;
pub mod place;
pub mod wcs;
pub mod words;
pub use avm::Avm;
pub use wcs::{Place, Sky};
