//! services/deletion: the rule that lets a user delete an item, and the removal of an item with its children and files.

mod policy;
mod removal;

pub use policy::can_delete;
pub use removal::remove;
