//! The WebAssembly extensions larafin loads from their folders: their manifests and registry, the calls the server makes into them (routes, events, tasks, hooks), and the web client they ship.

mod bindings;
pub mod calls;
mod extensions;
mod host;
mod listeners;
mod provider;

pub use bindings::larafin::extension::types::{EventKind, PlaybackDecision, Request as HostRequest, Response as HostResponse};
pub use calls::{Answer, check_password, detect_segments, dispatch, fetch_subtitle, find_lyrics, handle, intros, item_images, item_metadata, playback_start, search_subtitles};
pub use extensions::{Extension, Manifest, SETTINGS, TaskSpec, all, clients, dir, external_ids, get, host_settings, is_module, lang_of, load_all, mount_of, public_settings, put, run_task, running, schedule, set_enabled, settings, start, texts, unload_all, value, wanted_language, with_hook};
pub use host::{Caller, Server, UnlessInProcess, in_process_marks, route_in_process};
pub use provider::ExtensionsServiceProvider;
