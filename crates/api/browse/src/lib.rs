//! The browse routes: the genres, studios, persons and artists by name, the filters and counts of items, the intros and theme media of an item, and the search hints.

mod artists;
mod bounds;
mod empty;
mod facets;
mod genres;
mod hints;
mod intros;
mod persons;
mod provider;
mod requests;
mod routes;
mod studios;
mod theme;

pub use artists::{album_artists, artists};
pub use empty::{empty_list, empty_page};
pub use facets::{counts, filters};
pub use genres::{genres, music_genre, music_genres};
pub use intros::{intros, intros_for_user};
pub use persons::{person, persons};
pub use provider::BrowseServiceProvider;
pub use studios::{studio, studios};
pub use theme::theme_media;
