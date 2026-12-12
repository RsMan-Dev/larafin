//! The audio and subtitle languages of an item and of what it contains, kept by the hooks for the language filters.

use std::collections::{BTreeSet, HashMap};

use laravel::db;
use laravel::str::Uuid;

use crate::models::{Item, LazyJson, Media};

/// The codes of the audio and subtitle tracks, sorted and unique; a track without a language is `und`.
#[derive(Clone, Default, PartialEq)]
pub struct Tracks {
    pub audio: BTreeSet<String>,
    pub subtitle: BTreeSet<String>,
}

/// An item's own tracks, those of its media and of its alternate versions', and the tracks of what it contains.
#[derive(Clone, Default, PartialEq)]
pub struct Languages {
    pub own: Tracks,
    pub contained: Tracks,
}

/// What `all_languages` reads of an item: where it hangs, and its media.
pub struct Node<'a> {
    pub parent: Option<Uuid>,
    pub series: Option<Uuid>,
    pub primary: Option<Uuid>,
    pub media: Option<&'a Media>,
}

impl Tracks {
    fn of(media: &[&Media]) -> Tracks {
        let mut tracks = Tracks::default();
        for stream in media.iter().flat_map(|m| &m.streams) {
            let codes = match stream.kind.as_str() {
                "Audio" => &mut tracks.audio,
                "Subtitle" => &mut tracks.subtitle,
                _ => continue,
            };
            codes.insert(stream.language.as_deref().filter(|c| !c.is_empty()).unwrap_or("und").to_owned());
        }
        tracks
    }

    fn union(&mut self, other: &Tracks) {
        self.audio.extend(other.audio.iter().cloned());
        self.subtitle.extend(other.subtitle.iter().cloned());
    }
}

/// A set of codes as its column holds it: NULL when empty.
pub fn stored_list(codes: &BTreeSet<String>) -> Option<Vec<String>> {
    (!codes.is_empty()).then(|| codes.iter().cloned().collect())
}

fn lazy(list: Option<Vec<String>>) -> Option<LazyJson<Vec<String>>> {
    list.map(|list| db::Json(list).into())
}

/// The languages the four columns of `item` hold.
fn stored(item: &Item) -> Languages {
    let set = |list: &Option<LazyJson<Vec<String>>>| list.as_deref().into_iter().flatten().cloned().collect::<BTreeSet<String>>();
    Languages {
        own: Tracks { audio: set(&item.audio_languages), subtitle: set(&item.subtitle_languages) },
        contained: Tracks { audio: set(&item.contained_audio_languages), subtitle: set(&item.contained_subtitle_languages) },
    }
}

/// Writes `value` to the four columns of the item `id`, without the model events.
async fn write(id: Uuid, value: &Languages) -> laravel::Result<()> {
    Item::query().filter(Item::id.eq(id)).update()
        .audio_languages(lazy(stored_list(&value.own.audio)))
        .subtitle_languages(lazy(stored_list(&value.own.subtitle)))
        .contained_audio_languages(lazy(stored_list(&value.contained.audio)))
        .contained_subtitle_languages(lazy(stored_list(&value.contained.subtitle)))
        .await.map(|_| ())
}

/// The own tracks of `id`: its media and those of its alternate versions, except `skip`.
async fn own_of(id: Uuid, skip: Option<Uuid>) -> laravel::Result<Tracks> {
    let mut versions = Item::query().with(Item::media).filter(Item::primary_version_id.eq(id) | Item::id.eq(id));
    if let Some(skip) = skip {
        versions = versions.filter(Item::id.ne(skip));
    }
    let items = versions.get().await?;
    let docs: Vec<&Media> = items.iter().filter_map(|i| i.media_data()).collect();
    Ok(Tracks::of(&docs))
}

/// The tracks of what is under `id`, from its children's stored values, except `skip`.
async fn contained_of(id: Uuid, skip: Option<Uuid>) -> laravel::Result<Tracks> {
    let mut children = Item::query().filter((Item::parent_id.eq(id) | Item::series_id.eq(id)) & Item::id.ne(id));
    if let Some(skip) = skip {
        children = children.filter(Item::id.ne(skip));
    }
    let mut tracks = Tracks::default();
    for child in children.get().await? {
        let value = stored(&child);
        tracks.union(&value.own);
        tracks.union(&value.contained);
    }
    Ok(tracks)
}

/// Recomputes the languages of `ids` from the rows as they stand, writes those that change, and goes up from them:
/// their containers and their primary version. `skip` is an item leaving, which counts nowhere.
pub(crate) async fn refresh_languages(ids: Vec<Option<Uuid>>, skip: Option<Uuid>) -> laravel::Result<()> {
    for id in ids.into_iter().flatten() {
        let Some(item) = Item::query().filter(Item::id.eq(id)).first().await? else { continue };
        let value = Languages { own: own_of(id, skip).await?, contained: contained_of(id, skip).await? };
        if value == stored(&item) {
            continue;
        }
        write(id, &value).await?;
        Item::reindex_after_commit(vec![id]).await?;
        Box::pin(refresh_languages(vec![item.parent_id, item.series_id, item.primary_version_id], skip)).await?;
    }
    Ok(())
}

/// Adds the languages of `item`, about to move, to its new primary version's own and its new containers' contained, and up from them.
pub(crate) async fn add_languages(item: &Item) -> laravel::Result<()> {
    // The columns are written by plain queries, so the model in hand may not hold them.
    let Some(row) = Item::query().filter(Item::id.eq(item.id)).first().await? else { return Ok(()) };
    let value = stored(&row);
    let mut all = value.own.clone();
    all.union(&value.contained);
    let targets = [(item.primary_version_id, true, value.own), (item.parent_id, false, all.clone()), (item.series_id, false, all)];
    for (id, own, tracks) in targets {
        let Some(id) = id.filter(|id| *id != item.id) else { continue };
        let Some(target) = Item::query().filter(Item::id.eq(id)).first().await? else { continue };
        let mut next = stored(&target);
        if own { next.own.union(&tracks) } else { next.contained.union(&tracks) }
        if next == stored(&target) {
            continue;
        }
        write(id, &next).await?;
        Item::reindex_after_commit(vec![id]).await?;
        Box::pin(refresh_languages(vec![target.parent_id, target.series_id, target.primary_version_id], None)).await?;
    }
    Ok(())
}

/// Every item's languages, from the nodes: the rebuild and the migration write them.
pub fn all_languages(nodes: &HashMap<Uuid, Node>) -> HashMap<Uuid, Languages> {
    let mut docs: HashMap<Uuid, Vec<&Media>> = HashMap::new();
    let mut children: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for (id, node) in nodes {
        if let Some(media) = node.media {
            docs.entry(*id).or_default().push(media);
            if let Some(primary) = node.primary {
                docs.entry(primary).or_default().push(media);
            }
        }
        for parent in [node.parent, node.series].into_iter().flatten().filter(|p| p != id) {
            children.entry(parent).or_default().push(*id);
        }
    }
    let own: HashMap<Uuid, Tracks> = docs.iter().map(|(id, media)| (*id, Tracks::of(media))).collect();
    let mut memo = HashMap::new();
    nodes.keys().map(|id| (*id, Languages { own: own.get(id).cloned().unwrap_or_default(), contained: contained(*id, &children, &own, &mut memo, 0) })).collect()
}

/// What the items under `id` hold, a cycle of parents cut off at a fixed depth as `inherit_of` does.
fn contained(id: Uuid, children: &HashMap<Uuid, Vec<Uuid>>, own: &HashMap<Uuid, Tracks>, memo: &mut HashMap<Uuid, Tracks>, depth: u8) -> Tracks {
    if let Some(done) = memo.get(&id) {
        return done.clone();
    }
    if depth > 8 {
        return Tracks::default();
    }
    let mut tracks = Tracks::default();
    for &child in children.get(&id).into_iter().flatten() {
        if let Some(own) = own.get(&child) {
            tracks.union(own);
        }
        tracks.union(&contained(child, children, own, memo, depth + 1));
    }
    memo.insert(id, tracks.clone());
    tracks
}

impl Item {
    /// Recomputes every item's languages and writes the changed ones: the bulk writes skip the hooks, so the import and the
    /// version merges call it.
    pub async fn rebuild_languages() -> laravel::Result<()> {
        let items = Item::query().with(Item::media).get().await?;
        let nodes: HashMap<Uuid, Node> = items.iter().map(|item| (item.id, Node { parent: item.parent_id, series: item.series_id, primary: item.primary_version_id, media: item.media_data() })).collect();
        let values = all_languages(&nodes);
        let mut changed = Vec::new();
        for item in &items {
            let value = values.get(&item.id).cloned().unwrap_or_default();
            if value != stored(item) {
                write(item.id, &value).await?;
                changed.push(item.id);
            }
        }
        if !changed.is_empty() {
            Item::reindex(changed).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Node, all_languages};
    use crate::models::{Media, MediaStream};
    use laravel::str::Uuid;
    use std::collections::HashMap;

    fn media(streams: &[(&str, Option<&str>)]) -> Media {
        let streams = streams.iter().map(|(kind, language)| serde_json::from_value::<MediaStream>(serde_json::json!({ "index": 0, "type": kind, "language": language })).unwrap()).collect();
        Media { streams, ..Default::default() }
    }

    #[test]
    fn containers_hold_their_children_tracks_and_versions_add_to_their_primary() {
        let id = |n: u128| Uuid::from_u128(n);
        let episode = media(&[("Audio", Some("jpn")), ("Subtitle", None)]);
        let version = media(&[("Audio", Some("ger"))]);
        let nodes = HashMap::from([
            (id(1), Node { parent: None, series: None, primary: None, media: None }),
            (id(2), Node { parent: Some(id(1)), series: Some(id(1)), primary: None, media: None }),
            (id(3), Node { parent: Some(id(2)), series: Some(id(1)), primary: None, media: Some(&episode) }),
            (id(4), Node { parent: None, series: None, primary: Some(id(5)), media: Some(&version) }),
            (id(5), Node { parent: None, series: None, primary: None, media: None }),
        ]);
        let values = all_languages(&nodes);
        assert_eq!(values[&id(3)].own.audio.iter().collect::<Vec<_>>(), ["jpn"]);
        assert_eq!(values[&id(3)].own.subtitle.iter().collect::<Vec<_>>(), ["und"]);
        assert_eq!(values[&id(2)].contained.audio.iter().collect::<Vec<_>>(), ["jpn"]);
        assert_eq!(values[&id(1)].contained.audio.iter().collect::<Vec<_>>(), ["jpn"]);
        assert!(values[&id(1)].own.audio.is_empty());
        assert_eq!(values[&id(5)].own.audio.iter().collect::<Vec<_>>(), ["ger"]);
        assert!(values[&id(4)].own.subtitle.is_empty());
    }
}
