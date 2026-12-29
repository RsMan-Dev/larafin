//! Imports a Jellyfin 10.11 database into our tables, through `jellyfin:import`. Mapping rules: `docs/IMPORT.md`.

mod accounts;
mod console;
mod convert;
mod data;
mod display_preferences;
mod extras;
mod items;
mod kinds;
mod libraries;
mod lists;
mod people;
mod provider;
mod run;
mod sections;
mod tables;
mod user_data;

pub use display_preferences::{DisplayValue, HOME_SECTIONS, INDEXING};
pub use kinds::AIRS;
pub use provider::ImportServiceProvider;
pub use run::{Counts, run};
