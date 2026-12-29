//! TheMovieDb's cast and crew of an item, and the photos and biographies of its people.

use std::collections::HashMap;

use laravel::db;
use serde_json::Value;

use larafin_db::name_id::name_id;
use larafin_db::{Item, Person};
use larafin_settings::Tmdb;

use super::client::{fetch, image};
use crate::pictures::fetch_image;

/// Cast (30 first, by billing order) and the crew jobs we keep; they replace the item's people.
// Value: a TMDB response read field by field, most of them optional.
pub(crate) async fn people(item: &Item, found: &Value, replace_images: bool) -> laravel::Result<()> {
    let mut cast: Vec<&Value> = found["credits"]["cast"].as_array().into_iter().flatten().collect();
    cast.sort_by_key(|c| c["order"].as_i64().unwrap_or(i64::MAX));
    let mut credits: Vec<(&Value, &'static str, Option<&str>)> = cast.into_iter().take(30).map(|c| (c, "Actor", c["character"].as_str())).collect();
    credits.extend(found["credits"]["crew"].as_array().into_iter().flatten().filter_map(|c| Some((c, crew_kind(c["job"].as_str()?)?, None))));
    // One query for the known names, then the missing people are created once each.
    let mut names: Vec<String> = credits.iter().filter_map(|(c, _, _)| c["name"].as_str().filter(|n| !n.is_empty()).map(str::to_owned)).collect();
    names.sort_unstable();
    names.dedup();
    let mut known: HashMap<String, Person> = Person::query().filter(Person::name.is_in(&names)).get().await?.into_iter().map(|p| (p.name.clone(), p)).collect();
    let missing: Vec<String> = names.iter().filter(|n| !known.contains_key(*n)).cloned().collect();
    // The id hashes the lowercased name: a person known under another case already holds it.
    let rows: Vec<db::Values> = missing.iter().map(|name| db::values! { id: name_id("Person", name), name: name.clone(), sort_name: name.to_ascii_lowercase(), search_name: larafin_db::Item::search_key(name) }).collect();
    if !rows.is_empty() {
        db::table("people").insert_or_ignore(rows).await?;
    }
    let created: HashMap<laravel::str::Uuid, Person> = Person::query().filter(Person::id.is_in(missing.iter().map(|n| name_id("Person", n)).collect::<Vec<_>>())).get().await?.into_iter().map(|p| (p.id, p)).collect();
    laravel::search::sync(&created.values().cloned().collect::<Vec<_>>()).await?;
    known.extend(missing.iter().filter_map(|n| Some((n.clone(), created.get(&name_id("Person", n))?.clone()))));
    let mut rows = Vec::new();
    for (position, (credit, kind, role)) in credits.into_iter().enumerate() {
        let Some(name) = credit["name"].as_str().filter(|n| !n.is_empty()) else { continue };
        let Some(person) = known.get_mut(name) else { continue };
        let has = person.images.as_ref().is_some_and(|l| !l.is_empty());
        if let (Some(url), true) = (image(&credit["profile_path"], "original").as_deref(), replace_images || !has) {
            // A photo that cannot be downloaded or read leaves the person without one; the log says why.
            match fetch_image(url, "Primary", &person.id.simple().to_string()).await {
                Ok(entry) => person.update().images(Some(db::Json(vec![entry]))).await?,
                Err(e) => tracing::warn!(person = name, error = ?e, "TMDB person photo skipped"),
            }
        }
        rows.push(db::values! { item_id: item.id, person_id: person.id, kind: kind, role: role.map(str::to_owned), position: position as i32 });
    }
    // Join row without a model: delete all the item's rows, then insert several per person, which sync/attach cannot do.
    db::table("item_person").filter(db::col("item_id").eq(item.id)).delete().await?;
    if !rows.is_empty() {
        db::table("item_person").insert(rows).await?;
    }
    laravel::search::sync(item).await?;
    Ok(())
}

/// A TMDB photo for a person who has none, by its TMDB id or else the first name match; false when TMDB has none.
pub async fn person_photo(person: &mut Person, tmdb: &Tmdb) -> laravel::Result<bool> {
    let found = match person.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| !i.is_empty()) {
        Some(id) => fetch(tmdb, &format!("person/{id}"), &[]).await?,
        None => fetch(tmdb, "search/person", &[("query", person.name.clone())]).await?["results"][0].clone(),
    };
    let Some(url) = image(&found["profile_path"], "original") else { return Ok(false) };
    let entry = fetch_image(&url, "Primary", &person.id.simple().to_string()).await?;
    person.update().images(Some(db::Json(vec![entry]))).await?;
    Ok(true)
}

/// Jellyfin's on-demand refresh of a person's detail: TMDB's biography and photo while the person has neither,
/// at most every 3 days; nothing without a TMDB key. The date is kept even when TMDB has no match.
pub async fn refresh_person(person: &mut Person, tmdb: &Tmdb) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let complete = person.overview.as_deref().is_some_and(|o| !o.trim().is_empty()) && person.images.is_some();
    let stale = person.date_last_refreshed.is_none_or(|at| now.as_second() - at.as_second() > 3 * 86_400);
    if tmdb.key.is_empty() || complete || !stale {
        return Ok(());
    }
    let id = match person.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| !i.is_empty()) {
        Some(id) => Some(id.clone()),
        None => fetch(tmdb, "search/person", &[("query", person.name.clone())]).await?["results"][0]["id"].as_u64().map(|id| id.to_string()),
    };
    let biography = match id {
        Some(id) => fetch(tmdb, &format!("person/{id}"), &[]).await?["biography"].as_str().filter(|b| !b.trim().is_empty()).map(str::to_owned),
        None => None,
    };
    person.update().overview(biography).date_last_refreshed(Some(now)).await?;
    if person.images.is_none() {
        person_photo(person, tmdb).await?;
    }
    Ok(())
}

/// The Jellyfin kind of a TMDB crew job; the other jobs are not imported.
fn crew_kind(job: &str) -> Option<&'static str> {
    Some(match job {
        "Director" => "Director",
        "Writer" | "Screenplay" => "Writer",
        "Producer" => "Producer",
        "Composer" => "Composer",
        _ => return None,
    })
}

