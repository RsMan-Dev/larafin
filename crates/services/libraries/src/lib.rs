//! services/libraries: the library folders as clients name them, the options they report, and the children counted per library.

mod children;
mod created;
mod options;
mod paths;

pub use children::{forget_library_children, library_children};
pub use created::Created;
pub use options::reported;
pub use paths::{relative, shown};
