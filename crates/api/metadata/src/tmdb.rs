use larafin_db::Item;
use larafin_metadata::{fetch, image, path, tmdb_id_of};
use larafin_settings::Tmdb;

use crate::providers::PROVIDER;
use crate::remote_image::RemoteImage;

/// TMDb's pictures of a movie, trailer, series, collection or person; seasons and episodes have none here.
pub(crate) async fn tmdb_images(item: &Item, tmdb: &Tmdb, preferred: &str) -> laravel::Result<Vec<RemoteImage>> {
    let Some(path) = path(&item.kind) else { return Ok(vec![]) };
    let Some(id) = tmdb_id_of(tmdb, path, item.provider_ids.as_deref()).await?.filter(|i| i.chars().all(|c| c.is_ascii_digit())) else { return Ok(vec![]) };
    let found = fetch(tmdb, &format!("{path}/{id}/images"), &[]).await?;
    let mut list = Vec::new();
    for (field, origin) in [("posters", "Primary"), ("backdrops", "Backdrop"), ("logos", "Logo"), ("stills", "Primary"), ("profiles", "Primary")] {
        for i in found[field].as_array().into_iter().flatten() {
            let language = image_language(i["iso_639_1"].as_str().unwrap_or_default(), i["iso_3166_1"].as_str().unwrap_or_default(), preferred);
            let kind = if origin == "Backdrop" && !language.is_empty() { "Thumb" } else { origin };
            let size = if origin == "Backdrop" { "w780" } else { "w500" };
            list.push(RemoteImage { thumbnail_url: image(&i["file_path"], size), height: i["height"].as_i64(), width: i["width"].as_i64(), community_rating: i["vote_average"].as_f64(),
                vote_count: i["vote_count"].as_i64(), language: Some(language), ..RemoteImage::new(PROVIDER, image(&i["file_path"], "original"), kind) });
        }
    }
    Ok(list)
}

/// Jellyfin's TMDb image language: the image's own, or the request's when the image has the request's region or language.
fn image_language(lang: &str, region: &str, request: &str) -> String {
    if lang.is_empty() || lang.eq_ignore_ascii_case("xx") {
        return String::new();
    }
    let parts: Vec<&str> = request.split('-').collect();
    if parts.len() != 2 || !parts[0].eq_ignore_ascii_case(lang) {
        return lang.to_owned();
    }
    let wanted = parts[1];
    let same_region = if wanted == "419" { !region.eq_ignore_ascii_case("ES") } else { wanted.eq_ignore_ascii_case("CH") || region.eq_ignore_ascii_case(wanted) };
    if region.is_empty() || same_region { request.to_owned() } else { format!("{lang}-{}", region.to_ascii_uppercase()) }
}
