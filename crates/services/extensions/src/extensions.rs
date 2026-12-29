//! Extensions: one folder each under `storage/extensions`, holding `extension.json`, and optionally
//! `server.wasm` (a component of `wit/extension.wit`), `client.js` and `style.css` for the web client.
//! No hook runs on the path of a page: the client mounts its slots after the first render.

mod loading;
mod manifest;
mod registry;
mod service;
mod store;
mod tasks;
mod translations;
mod web;

pub use loading::{dir, load_all, set_enabled, start, unload_all};
pub use service::Extensions;
pub use manifest::{Manifest, TaskSpec};
pub use registry::{Extension, all, external_ids, get, mount_of, with_hook};
pub use store::{SETTINGS, host_settings, public_settings, put, settings, value};
pub use tasks::{run_task, running, schedule};
pub use web::{clients, is_module, lang_of, texts, wanted_language};

pub(crate) use store::{forget, keys, values};
