//! The Obsidian integration: a reMarkable and an Obsidian vault kept in step, the way rMObsidian does it, inside the
//! server. The vault is read and written where Self-hosted LiveSync keeps it, in CouchDB.

pub mod livesync;
pub mod vault;
pub mod difflib;
pub mod mdline;
pub mod rmtext;
pub mod merge;
pub mod svg;
pub mod mdpdf;
pub mod account;
pub mod engine;
pub mod notebooks;
pub mod notes;
pub mod state;
