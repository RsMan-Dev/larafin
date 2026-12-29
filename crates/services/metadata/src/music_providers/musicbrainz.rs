//! MusicBrainz's ids, artists and releases, one request a second.

use std::collections::BTreeMap;

use laravel::container::singleton;
use serde_json::Value;

use super::get;

pub(crate) const MUSICBRAINZ: &str = "https://musicbrainz.org/ws/2";

/// MusicBrainz JSON for one lookup by id or one search: `path` names the entity, `query` its options.
async fn musicbrainz(path: &str, query: &[(&str, &str)]) -> laravel::Result<Value> {
    musicbrainz_turn().await?;
    get(&format!("{MUSICBRAINZ}/{path}"), &[query, &[("fmt", "json")][..]].concat()).await
}

/// The entries under `key` of a MusicBrainz search answer.
async fn musicbrainz_search(entity: &str, query: &str, key: &str) -> laravel::Result<Vec<Value>> {
    let found = musicbrainz(&format!("{entity}/"), &[("query", query)]).await?;
    Ok(found[key].as_array().cloned().unwrap_or_default())
}

/// The MusicBrainz artist its id names, else the artists found by name (accents retried), as the provider does.
pub async fn search_musicbrainz_artist(mbid: Option<&str>, name: &str) -> laravel::Result<Vec<Value>> {
    if let Some(id) = mbid
        && let Ok(artist) = musicbrainz(&format!("artist/{id}"), &[("inc", "aliases")]).await {
            return Ok(vec![artist]);
        }
    if name.is_empty() {
        return Ok(vec![]);
    }
    let found = musicbrainz_search("artist", &format!("\"{name}\""), "artists").await?;
    if !found.is_empty() || name.is_ascii() {
        return Ok(found);
    }
    musicbrainz_search("artist", &format!("artistaccent:\"{name}\""), "artists").await
}

/// The MusicBrainz releases of a music album: the release its id names, else the releases of its release group,
/// else a release search by name and artist (or by the album artist's id).
pub async fn search_musicbrainz_album(ids: &BTreeMap<String, String>, name: &str, album_artist: &str) -> laravel::Result<Vec<Value>> {
    const INC: &[(&str, &str)] = &[("inc", "artists+release-groups")];
    if let Some(release) = ids.get("MusicBrainzAlbum")
        && let Ok(found) = musicbrainz(&format!("release/{release}"), INC).await {
            return Ok(vec![found]);
        }
    if let Some(group) = ids.get("MusicBrainzReleaseGroup")
        && let Ok(found) = musicbrainz(&format!("release-group/{group}"), &[("inc", "releases")]).await {
            let mut releases = vec![];
            for id in found["releases"].as_array().into_iter().flatten().filter_map(|r| r["id"].as_str()) {
                if let Ok(full) = musicbrainz(&format!("release/{id}"), INC).await {
                    releases.push(full);
                }
            }
            return Ok(releases);
        }
    // Same query as MusicBrainzAlbumProvider, its trailing `c` included.
    let name = name.replace('"', "");
    let query = match ids.get("MusicBrainzAlbumArtist") {
        Some(arid) => format!("\"{name}\" AND arid:{arid}"),
        None => format!("\"{name}\" AND artist:\"{album_artist}\"c"),
    };
    musicbrainz_search("release", &query, "releases").await
}

/// When the last MusicBrainz request was sent: one pace for the whole process, so that refreshes running together share it.
struct MusicBrainzPace {
    last: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

#[singleton]
async fn musicbrainz_pace() -> laravel::Result<MusicBrainzPace> {
    Ok(MusicBrainzPace { last: tokio::sync::Mutex::new(None) })
}

/// MusicBrainz allows one request a second per client: a library refresh waits its turn.
pub(crate) async fn musicbrainz_turn() -> laravel::Result<()> {
    let pace = laravel::resolve::<MusicBrainzPace>().await?;
    let mut last = pace.last.lock().await;
    if let Some(at) = *last {
        tokio::time::sleep_until(at + std::time::Duration::from_secs(1)).await;
    }
    *last = Some(tokio::time::Instant::now());
    Ok(())
}

