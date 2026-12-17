//! Duplicates and similar photos, found by how they look, never by their metadata.
//!
//! **Duplicates** are the same picture: a copy a messenger sent on (smaller, compressed again,
//! cut a little, without metadata, with another date), a screenshot of the photo, the same file
//! uploaded twice. **Similar photos** are a series: shots of the same moment, seconds apart.

pub mod groups;
pub mod look;
pub mod matching;
pub mod merge;
pub mod points;
pub mod store;
pub mod testing;

pub use groups::{Group, Kind, Summary};
