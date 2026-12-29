//! The metadata editor of jellyfin-web: an admin edits one item.

use laravel::model::{joined, row};
use laravel::str::Uuid;

use larafin_db::name_id::name_id;
use larafin_db::{Genre, Image, Item, ItemGenre, LazyJson};

/// The items under `roots`, children and grandchildren alike, each once.
pub async fn descendants(roots: Vec<Uuid>) -> laravel::Result<Vec<Uuid>> {
    let mut seen: std::collections::HashSet<Uuid> = roots.iter().copied().collect();
    let mut frontier = roots;
    let mut all = Vec::new();
    while !frontier.is_empty() {
        let children: Vec<Uuid> = Item::query().filter(Item::series_id.is_in(&frontier) | Item::parent_id.is_in(&frontier)).pluck(Item::id).await?;
        frontier = children.into_iter().filter(|c| seen.insert(*c)).collect();
        all.extend(frontier.iter().copied());
    }
    Ok(all)
}

pub async fn sync_genres(item: &Item, names: &[String]) -> laravel::Result<()> {
    let mut names: Vec<String> = names.iter().map(|g| g.trim().to_owned()).filter(|g| !g.is_empty()).collect();
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.to_lowercase()));
    let known: Vec<String> = Genre::query().filter(Genre::name.is_in(&names)).pluck(Genre::name).await?;
    let missing: Vec<String> = names.iter().filter(|n| !known.contains(n)).cloned().collect();
    Genre::insert(missing.iter().map(|name| row!(Genre { id: name_id("Genre", name), name: name.clone() }))).await?;
    // A bulk insert fires no model event: an external search engine learns of the new genres here.
    if !missing.is_empty() {
        laravel::search::sync(Genre::query().filter(Genre::name.is_in(&missing))).await?;
    }
    let ids: std::collections::HashMap<String, Uuid> = Genre::query().filter(Genre::name.is_in(&names)).get().await?.into_iter().map(|g| (g.name, g.id)).collect();
    let ids: Vec<_> = names.iter().enumerate().filter_map(|(i, n)| Some((*ids.get(n)?, joined!(ItemGenre { position: i as i32 })))).collect();
    item.genres().sync(ids).await?;
    // A relation write fires no model event, so the item's document is synced here.
    laravel::search::sync(item).await
}

pub fn images(item: &Item) -> Vec<Image> {
    item.images.as_deref().cloned().unwrap_or_default()
}

/// A backdrop is one more; any other kind replaces the image of that kind.
pub async fn add_image(item: &mut Item, entry: Image) -> laravel::Result<()> {
    let mut list = images(item);
    if entry.kind != "Backdrop" {
        list.retain(|i| i.kind != entry.kind);
    }
    list.push(entry);
    item.update().images(Some(LazyJson::from(list))).await?;
    crate::local_metadata::save(item.id).await;
    Ok(())
}
