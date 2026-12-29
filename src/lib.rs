mod app;
pub mod config;
pub mod extensions;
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
pub mod services;
pub mod testing;

pub use app::{configure, create};
