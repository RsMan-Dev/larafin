mod app;
pub mod config;
pub mod extensions;
mod console;
pub mod hls;
pub mod http;
pub mod jellyfin;
pub mod jobs;
pub mod listeners;
pub mod mail;
pub mod models;
pub mod monitor;
pub mod openapi;
pub mod policies;
pub mod prelude;
pub mod routes;
pub mod scan;
pub mod search;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod testing;
pub mod xml;

pub use app::{configure, create};
