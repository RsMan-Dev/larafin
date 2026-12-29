//! The accounts of larafin: who may sign in and from where, the device tokens a request is read by, and the users and
//! their sessions. It knows users and devices, not the routes that expose them: those are the `api` crates'.

mod access;
mod api_token;
mod auth;
mod boot;
mod header;
mod localization;
mod password;
mod provider;
mod quick_connect;
mod sign_in;
mod signed_in;
mod startup;
mod token_cache;
mod user_resource;
mod users;

pub use access::{DAYS, local, message, network, private, refusal};
pub use api_token::{Api, of, revoke};
pub use auth::{DeviceTokens, device, session, user_of};
pub use boot::BOOTED;
pub use header::{auth_header, field, hash, token};
pub use localization::lists;
pub use password::{keep, verify as password_matches};
pub use provider::AccountsServiceProvider;
pub use quick_connect::{Client, Pending, available, redeem};
pub use sign_in::{SignIn, issue_token, refused, session_ended, sign_in, verify};
pub use signed_in::SignedIn;
pub use startup::{RUNNING, first_run, open, pending};
pub use token_cache::forget;
pub use user_resource::{UserResource, UserView};
pub use users::{UserChoice, target};
