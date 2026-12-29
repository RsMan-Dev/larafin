//! TheAudioDB and MusicBrainz for music artists and albums, as Jellyfin's built-in plugins fill them on a refresh.

mod audiodb;
mod musicbrainz;
mod refresh;

pub use audiodb::{images, search_audiodb_artist};
pub use musicbrainz::{search_musicbrainz_album, search_musicbrainz_artist};
pub use refresh::refresh;

use audiodb::Record;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use laravel::http::client;

#[derive(Deserialize, schemars::JsonSchema)]
pub(crate) struct Found {
    #[serde(alias = "album", alias = "release-groups")]
    pub(crate) artists: Option<Vec<Record>>,
}

pub fn strip_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

pub(crate) async fn get<T: DeserializeOwned>(url: &str, query: &[(&str, &str)]) -> laravel::Result<T> {
    let agent = concat!("Larafin/", env!("CARGO_PKG_VERSION"));
    let response = client::get(url).query(query).user_agent(agent).accept_json().await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    response.json::<T>().map_err(|_| laravel::abort(502))
}

/// The first record of a TheAudioDB or MusicBrainz list answer.
pub(crate) async fn first(url: &str, query: &[(&str, &str)]) -> laravel::Result<Option<Record>> {
    Ok(get::<Found>(url, query).await?.artists.and_then(|list| list.into_iter().next()))
}

