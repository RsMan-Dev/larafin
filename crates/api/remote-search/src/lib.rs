//! Remote search and apply for the items a library identifies online: TheMovieDb, The Open Movie Database, MusicBrainz and TheAudioDB.

mod apply;
mod audiodb;
mod kinds;
mod musicbrainz;
mod omdb;
mod provider;
mod routes;
mod search;

pub use apply::apply;
pub use provider::RemoteSearchServiceProvider;
pub use search::search;
