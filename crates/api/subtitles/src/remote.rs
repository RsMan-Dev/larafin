use base64::Engine;
use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::{AdminPolicy, User};
use larafin_json::Json;
use larafin_openapi::UseApi;
use larafin_subtitle_files::keep;

use crate::access::video;

/// Jellyfin's `RemoteSubtitleInfo`.
#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteSubtitle {
    #[serde(rename = "ThreeLetterISOLanguageName")]
    language: String,
    id: String,
    provider_name: String,
    name: String,
    format: String,
    hearing_impaired: bool,
    forced: bool,
}

/// An extension's subtitle id, with the extension it came from, as one opaque path segment.
pub(crate) fn remote_id(extension: &str, id: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{extension}\n{id}"))
}

pub(crate) fn parse_remote_id(id: &str) -> Option<(String, String)> {
    let text = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(id).ok()?).ok()?;
    text.split_once('\n').map(|(e, i)| (e.to_owned(), i.to_owned()))
}

/// `GET /items/{id}/remote_search/subtitles/{language}`: what the extensions with the `subtitles` hook find.
pub async fn search_remote(Authenticated(user): Authenticated<User>, Params((id, language)): Params<(String, String)>) -> laravel::Result<Json<Vec<RemoteSubtitle>>> {
    let item = video(&user, &id).await?;
    let found = larafin_extensions::search_subtitles(&item, &language).await?;
    Ok(Json(found.into_iter().map(|(extension, s)| RemoteSubtitle {
        id: remote_id(&extension, &s.id), provider_name: larafin_extensions::get(&extension).map_or(extension, |e| e.manifest.name.clone()),
        name: s.name, format: s.format, language: s.language, hearing_impaired: s.hearing_impaired, forced: false,
    }).collect()))
}

/// `POST /items/{id}/remote_search/subtitles/{subtitle}`: downloads the file and adds it as an external track.
pub async fn download_remote(Authenticated(user): Authenticated<User>, Params((id, subtitle)): Params<(String, String)>) -> laravel::Result<NoContent> {
    let mut item = video(&user, &id).await?;
    let (extension, id) = parse_remote_id(&subtitle).or_abort(404)?;
    // As Jellyfin: a failed download is logged and still answers 204.
    match larafin_extensions::fetch_subtitle(&extension, &id).await {
        Some(file) => keep(&mut item, file.language, file.format.to_ascii_lowercase(), false, false, file.data).await?,
        None => tracing::warn!(item = %item.id, "subtitle download failed"),
    }
    Ok(NoContent)
}

/// `GET /providers/subtitles/subtitles/{subtitle}`: the file itself, without adding it.
pub async fn remote_file(Authenticated(user): Authenticated<User>, Params(subtitle): Params<String>) -> laravel::Result<UseApi<Response, media::Text>> {
    user.authorize(AdminPolicy::manage_subtitles, ()).await?;
    let (extension, id) = parse_remote_id(&subtitle).or_abort(404)?;
    let file = larafin_extensions::fetch_subtitle(&extension, &id).await.or_abort(404)?;
    Ok(file.data.with_header("content-type", "text/plain; charset=utf-8").into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_remote_id_reads_back() {
        let id = super::remote_id("opensubtitles", "12_34\nx");
        assert_eq!(super::parse_remote_id(&id), Some(("opensubtitles".into(), "12_34\nx".into())));
        assert_eq!(super::parse_remote_id("@@"), None);
    }
}
