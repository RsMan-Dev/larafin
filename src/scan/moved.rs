//! The user data of a file moved or renamed between two scans, kept by the item the scan made for it.

use std::collections::HashSet;

use laravel::str::Uuid;

use crate::jellyfin::resources::data_key;
use crate::models::{Item, UserItem};

/// Hands the user data (played, resume point, favorite) of each gone item to the one new item that is the same file:
/// same kind, and either the same file name and size, or the same user data key when that key is more than the item's
/// own id, as Jellyfin finds user data by that key. Two candidates match none: a guess could hand over the wrong film.
pub async fn keep_user_data(items: &[Item], gone: &[Uuid], added: &[Uuid]) -> laravel::Result<()> {
    let key = |i: &Item| Some(data_key(i, items.iter().find(|s| Some(s.id) == i.series_id))).filter(|k| *k != i.id.hyphenated().to_string());
    let name = |i: &Item| i.path.as_deref().and_then(|p| p.rsplit('/').next()).map(str::to_owned);
    let same_file = |a: &Item, b: &Item| name(a).is_some() && name(a) == name(b) && a.size.is_some() && a.size == b.size;
    let same = |a: &Item, b: &Item| a.kind == b.kind && (same_file(a, b) || key(a).is_some_and(|k| Some(k) == key(b)));
    if gone.is_empty() || added.is_empty() {
        return Ok(());
    }
    let new = Item::query().filter(Item::id.is_in(added)).get().await?;
    let mut taken = HashSet::new();
    for old in items.iter().filter(|i| gone.contains(&i.id)) {
        if let [found] = new.iter().filter(|n| !taken.contains(&n.id) && same(old, n)).collect::<Vec<_>>().as_slice() {
            taken.insert(found.id);
            UserItem::query().filter(UserItem::item_id.eq(old.id)).update().item_id(found.id).await?;
        }
    }
    Item::reindex(taken.into_iter().collect()).await
}
