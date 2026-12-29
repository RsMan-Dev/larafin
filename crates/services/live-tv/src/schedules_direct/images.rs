//! The artwork of the guide: the index of the programmes' images, the image each programme shows, and the images kept in the local cache.

use laravel::http::client;
use laravel::time::Timestamp;
use serde_json::Value;

use super::replies::{Details, Image, ScheduledProgram, ShowImages};
use super::session::{API, Session, code, parse};
use larafin_item_resources::logo_tag;

/// The artwork index takes 500 programme ids a request; only programmes ending within the cache window get images.
const MAX_IMAGE_PROGRAMS_PER_REQUEST: usize = 500;

const IMAGE_CACHE_DAYS: i64 = 2;

/// Codes saying the account's image downloads are used up for the day.
const IMAGE_LIMIT_CODES: [i64; 2] = [5002, 5003];

const IMAGE_NOT_FOUND: i64 = 5000;

const MAX_REJECTED_IMAGES: usize = 10_000;

/// Whether the airing ends inside the image window, as Jellyfin's `WillBeImageCached`.
pub(super) fn will_be_cached(airing: &ScheduledProgram) -> bool {
    let Some(start) = airing.air_date_time.as_deref().and_then(|s| s.parse::<Timestamp>().ok()) else { return false };
    start.as_second() + airing.duration < laravel::now().timestamp().as_second() + IMAGE_CACHE_DAYS * 86_400
}

/// Jellyfin's `GetProgramImage`: the artwork nearest the aspect, the widest first on a tie; `text` is the flag ("yes" or "no"), None takes all.
/// A relative address is downloaded by `Session::resolve`, with the account's token.
fn guide_image(program_id: &str, images: &[ShowImages], text: Option<&str>, aspect: f64) -> Option<String> {
    let show = images.iter().find(|s| s.program_id.as_deref().is_some_and(|p| program_id.starts_with(p)))?;
    show.data
        .iter()
        .filter(|i| text.is_none_or(|t| i.text.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(t))))
        .filter(|i| i.uri.as_deref().is_some_and(|u| !u.trim().is_empty()))
        .min_by(|a, b| aspect_gap(a, aspect).total_cmp(&aspect_gap(b, aspect)).then(dimension(&b.height).cmp(&dimension(&a.height))))
        .and_then(|i| i.uri.clone())
}

fn dimension(value: &Option<String>) -> i64 {
    value.as_deref().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

fn aspect_gap(image: &Image, aspect: f64) -> f64 {
    let (width, height) = (dimension(&image.width), dimension(&image.height));
    let ratio = if width == 0 || height == 0 { 0.0 } else { width as f64 / height as f64 };
    (aspect - ratio).abs()
}

impl Session<'_> {
    /// The programme's artwork as Jellyfin's SetProgramImages picks it, each address made usable by `resolve`.
    pub(super) async fn artwork(&mut self, airing: &ScheduledProgram, detail: &Details, images: &[ShowImages]) -> [Option<String>; 3] {
        if !(will_be_cached(airing) && detail.has_image_artwork) {
            return [None, None, None];
        }
        let program_id = airing.program_id.as_deref().unwrap_or_default();
        let icon = guide_image(program_id, images, Some("yes"), 2.0 / 3.0).or_else(|| guide_image(program_id, images, None, 2.0 / 3.0));
        let thumb = guide_image(program_id, images, Some("yes"), 16.0 / 9.0).filter(|t| Some(t) != icon.as_ref());
        let backdrop = guide_image(program_id, images, Some("no"), 16.0 / 9.0);
        [self.resolve(icon).await, self.resolve(thumb).await, self.resolve(backdrop).await]
    }

    /// An absolute address is kept; a relative one is downloaded once into the local cache, and an address SD answered
    /// IMAGE_NOT_FOUND for is not asked again.
    async fn resolve(&mut self, uri: Option<String>) -> Option<String> {
        let uri = uri?;
        if uri.to_ascii_lowercase().contains("http") {
            return Some(uri);
        }
        let name = self.account.username;
        let known = self.memories.accounts.lock().unwrap().get(name).map(|m| (m.images.get(&uri).cloned(), m.rejected.contains(&uri)));
        match known {
            Some((Some(path), _)) => return Some(path),
            Some((None, true)) => return None,
            _ => {}
        }
        let bytes = client::get(format!("{API}/image/{uri}?token={}", self.token)).await.ok()?.bytes().to_vec();
        if let Ok(image) = larafin_images::store_bytes(bytes.clone(), "Primary", &logo_tag(&uri)).await {
            self.memories.accounts.lock().unwrap().entry(name.to_owned()).or_default().images.insert(uri, image.path.clone());
            return Some(image.path);
        }
        let value: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        if code(&value) == IMAGE_NOT_FOUND {
            let mut memory = self.memories.accounts.lock().unwrap();
            let rejected = &mut memory.entry(name.to_owned()).or_default().rejected;
            if rejected.len() < MAX_REJECTED_IMAGES {
                rejected.insert(uri);
            }
        }
        None
    }

    /// The artwork index of the programmes, or none once the account's image limit was hit on `day` (UTC); a failed batch keeps the ones before it.
    pub(super) async fn images(&mut self, ids: &[String], day: &str) -> Vec<ShowImages> {
        let mut found = Vec::new();
        if ids.is_empty() || self.memories.accounts.lock().unwrap().get(self.account.username).and_then(|m| m.image_limit.as_deref()) == Some(day) {
            return found;
        }
        for batch in ids.chunks(MAX_IMAGE_PROGRAMS_PER_REQUEST) {
            let Ok(value) = self.call(|t| client::post(format!("{API}/metadata/programs/")).json(batch).header("token", t)).await else { break };
            let Ok(shows) = parse::<Vec<ShowImages>>(value) else { break };
            let limited = shows.iter().any(|s| s.code.is_some_and(|c| IMAGE_LIMIT_CODES.contains(&c)));
            found.extend(shows.into_iter().filter(|s| s.code.unwrap_or(0) == 0));
            if limited {
                self.memories.accounts.lock().unwrap().entry(self.account.username.to_owned()).or_default().image_limit = Some(day.to_owned());
                break;
            }
        }
        found
    }
}
