//! The cover and the metadata of a book file: the package document of an EPUB, the ComicInfo.xml of a comic archive, or the sidecar OPF beside the file.

#[cfg(test)]
mod archives;
mod covers;
mod opf;

pub use covers::cover;
pub use opf::{Book, book_meta, date_of};
