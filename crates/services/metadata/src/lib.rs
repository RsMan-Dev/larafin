//! The metadata of items: what the providers find, the NFO files and pictures written beside the media, and the editor.

pub mod edit;
mod external_ids;
mod language;
mod local_metadata;
pub mod music_providers;
mod pictures;
mod provider;
mod providers;
mod remote_search;
mod tmdb;

pub use edit::{add_image, descendants, sync_genres};
pub use external_ids::{ExternalIdInfo, infos};
pub use language::{language, library_language};
pub use local_metadata::{remove, save};
pub use music_providers::{refresh, search_audiodb_artist, search_musicbrainz_album, search_musicbrainz_artist, strip_html};
pub use pictures::{download_from_extension, download_into};
pub use provider::MetadataServiceProvider;
pub use providers::enabled;
pub use remote_search::{RemoteSearchResult, SearchInfo, id, premiere, search_info, tmdb_id};
pub use tmdb::{apply_details, episode_details, fetch, image, path, person_photo, refresh_person, season_details, tmdb_id_of, tmdb_search, year};
