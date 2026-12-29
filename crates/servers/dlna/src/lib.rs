//! The DLNA media server, as Jellyfin's `dlna` plugin: televisions and players of the local network find the server (`ssdp`),
//! browse the libraries of one account (`directory`) and play from plain URLs. Off until `DLNA_USER` names the account.
//!
//! Nothing here asks for a password, as DLNA has none: every route answers the local network only, never a request a proxy passed on.
mod control;
mod description;
mod didl;
mod directory;
mod media;
mod provider;
mod request;
mod routes;
mod ssdp;

pub use provider::DlnaServiceProvider;
pub use ssdp::start;
