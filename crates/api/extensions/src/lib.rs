//! `/extensions`: the dashboard's list and settings, the files of each extension's web client, its
//! API (`/extensions/{id}/api/...`, answered by its `routes` hook) and its tasks.

mod call;
mod dashboard;
mod file;
mod login;
mod provider;
mod routes;
mod youtube;

pub use call::mounted;
pub use login::login;
pub use provider::ExtensionsApiServiceProvider;
