//! api/users: Jellyfin's user routes, sign-in and sign-out beside them, and the sessions a user ends.

mod manage;
mod password;
mod profile;
mod provider;
mod routes;
mod sign_in;

pub use manage::{destroy, index, policy, store, update};
pub use password::{password, password_of};
pub use profile::{configuration, configuration_of, me, show};
pub use provider::UsersServiceProvider;
pub use sign_in::{authenticate_by_name, logout, public};
