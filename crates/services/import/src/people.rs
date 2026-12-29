//! Genres and people, with their links to items.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use laravel::db::{self, Values, values};
use laravel::str::Uuid;

use crate::extras::Extra;
use crate::items::Base;
use crate::kinds::NAME_KINDS;
use crate::tables::read;
use larafin_db::name_id::name_id;

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ItemValueRow {
    ItemValueId: Uuid,
    r#Type: i64,
    Value: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ItemValueMapRow {
    ItemId: Uuid,
    ItemValueId: Uuid,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PeopleRow {
    Id: Uuid,
    Name: String,
    PersonType: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PersonMapRow {
    ItemId: Uuid,
    PeopleId: Uuid,
    Role: String,
    ListOrder: Option<i64>,
}

pub(crate) async fn genres(ids: &HashSet<Uuid>) -> laravel::Result<(Vec<Values>, Vec<Values>, HashMap<String, Uuid>)> {
    let names: HashMap<Uuid, String> =
        read::<ItemValueRow>("ItemValues").await?.into_iter().filter(|v| v.r#Type == 2).map(|v| (v.ItemValueId, v.Value)).collect();
    let links: Vec<(Uuid, Uuid)> = read::<ItemValueMapRow>("ItemValuesMap")
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.ItemId) && names.contains_key(&m.ItemValueId))
        .map(|m| (m.ItemId, m.ItemValueId))
        .collect();
    // Jellyfin's Genre items carry the id clients know, not the ItemValues row; names differing in case share it.
    let id_of = |value: &Uuid| name_id("Genre", &names[value]);
    let by_name: HashMap<String, Uuid> = links.iter().map(|l| (names[&l.1].clone(), id_of(&l.1))).collect();
    let mut seen = HashSet::new();
    let genres = by_name.iter().filter(|(_, id)| seen.insert(**id)).map(|(name, id)| values! { id: *id, name: name.clone() }).collect();
    // Position follows the source order, so an item's genres come back in the same order on every backend.
    let mut seen_pairs = HashSet::new();
    let mut next: HashMap<Uuid, i32> = HashMap::new();
    let mut genre_items = Vec::new();
    for (item, value) in &links {
        let genre = id_of(value);
        if seen_pairs.insert((*item, genre)) {
            let position = next.entry(*item).or_insert(0);
            genre_items.push(values! { genre_id: genre, item_id: *item, position: *position });
            *position += 1;
        }
    }
    Ok((genres, genre_items, by_name))
}

/// Copies the images Jellyfin keeps by name, `metadata/{Genre,MusicGenre,Studio}/<folder>`, to our `local` disk at the same paths.
pub(crate) async fn named_images(config_dir: &Path, genres: Vec<String>) -> laravel::Result<()> {
    let studios: Vec<String> = read::<ItemValueRow>("ItemValues").await?.into_iter().filter(|v| v.r#Type == 3).map(|v| v.Value).collect();
    let local = laravel::storage::disk("local")?;
    for (kind, names) in [("Genre", &genres), ("MusicGenre", &genres), ("Studio", &studios)] {
        for name in names {
            let folder = larafin_db::name_id::folder(name);
            let Ok(entries) = std::fs::read_dir(config_dir.join("metadata").join(kind).join(&folder)) else { continue };
            for entry in entries.flatten().filter(|e| e.path().is_file()) {
                let path = format!("metadata/{kind}/{folder}/{}", entry.file_name().to_string_lossy());
                local.put(&path, tokio::fs::read(entry.path()).await?).await?;
            }
        }
    }
    Ok(())
}

/// The person, studio and genre items of Jellyfin, by id, with our kind of each and its name.
pub(crate) fn name_kinds(base: &[Base]) -> HashMap<Uuid, (&'static str, String)> {
    base.iter()
        .filter_map(|b| {
            let (_, kind) = NAME_KINDS.iter().find(|(suffix, _)| b.r#Type.ends_with(suffix))?;
            Some((b.Id, (*kind, b.Name.clone()?)))
        })
        .collect()
}

pub(crate) async fn people(ids: &HashSet<Uuid>, persons: &HashMap<String, Uuid>, x: &Extra) -> laravel::Result<(Vec<Values>, Vec<Values>)> {
    let peoples: HashMap<Uuid, PeopleRow> = read::<PeopleRow>("Peoples").await?.into_iter().map(|p| (p.Id, p)).collect();
    let maps: Vec<PersonMapRow> = read::<PersonMapRow>("PeopleBaseItemMap")
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.ItemId) && peoples.contains_key(&m.PeopleId))
        .collect();
    // Jellyfin keeps a row per name and credit type; /Persons hands back one per lowercased name, the lowest row's, under
    // the id of the Person item of that name, credited or not (SQL lower(): ASCII only).
    let mut lowest: HashMap<String, Uuid> = HashMap::new();
    let uncredited = peoples.values().filter(|p| persons.contains_key(&p.Name)).map(|p| p.Id);
    for id in maps.iter().map(|m| m.PeopleId).chain(uncredited) {
        let row = lowest.entry(peoples[&id].Name.to_ascii_lowercase()).or_insert(id);
        *row = (*row).min(id);
    }
    // The Person item is found by a case-insensitive id (EnableNormalizedItemByNameIds, on by default) and lends its name.
    let items: HashMap<String, (Uuid, &String)> = persons.iter().map(|(name, id)| (name.to_lowercase(), (*id, name))).collect();
    let item_of = |name: &str| items.get(&name.to_lowercase()).copied();
    let person_of = |row: Uuid| {
        let first = &peoples[&lowest[&peoples[&row].Name.to_ascii_lowercase()]];
        item_of(&first.Name).map_or_else(|| name_id("Person", &first.Name), |(id, _)| id)
    };
    let people = lowest
        .values()
        .map(|id| {
            let row = &peoples[id].Name;
            let item = item_of(row);
            let images = item.and_then(|(pid, _)| x.images.get(&pid)).cloned().map(db::Json);
            let name = item.map_or(row, |(_, name)| name);
            values! { id: person_of(*id), name: name.clone(), sort_name: row.to_ascii_lowercase(), search_name: larafin_db::Item::search_key(name), images: images }
        })
        .collect();
    let mut seen = HashSet::new();
    let links = maps
        .iter()
        .filter(|m| seen.insert((m.ItemId, person_of(m.PeopleId), peoples[&m.PeopleId].PersonType.clone(), m.Role.clone())))
        .map(|m| {
            values! {
                item_id: m.ItemId,
                person_id: person_of(m.PeopleId),
                kind: peoples[&m.PeopleId].PersonType.clone().unwrap_or_default(),
                role: m.Role.clone(),
                position: m.ListOrder.unwrap_or(0) as i32,
            }
        })
        .collect();
    Ok((people, links))
}
