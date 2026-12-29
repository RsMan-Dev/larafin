//! A small XML reader for the documents the library reads: NFO files, XMLTV guides and HDHomeRun lineups.
//! No namespaces or CDATA; comments are skipped, the five predefined entities and character references unescaped.

mod text;
mod tree;

pub use text::{escape, unescape};
pub use tree::{Node, tree};
