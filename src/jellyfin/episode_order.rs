//! The order Jellyfin lists a series' episodes in, kept on each episode so a page reads only its own rows.
use std::collections::{HashMap, HashSet};

use laravel::db::Condition;
use laravel::str::Uuid;

use crate::models::Item;

/// The columns the order reads: a migration loads just these, whatever columns `Item` gains later.
#[derive(laravel::db::FromRow)]
pub struct Episode {
    pub id: Uuid,
    pub kind: String,
    pub parent_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    pub sort_name: String,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
}

impl From<&Item> for Episode {
    fn from(i: &Item) -> Self {
        Episode { id: i.id, kind: i.kind.clone(), parent_id: i.parent_id, series_id: i.series_id, sort_name: i.sort_name.clone(),
            index_number: i.index_number, parent_index_number: i.parent_index_number }
    }
}

/// Per episode: its place in the series listing (`None` when no season lists it), then in aired order.
fn positions(series: Uuid, seasons: &[&Episode], episodes: &[&Episode]) -> Vec<(Uuid, Option<i32>, i32)> {
    // Aired order: specials first, by number, then by season and number (missing ones count as -1); then by name.
    let key = |e: &Episode| match e.parent_index_number {
        Some(0) => (0, i64::from(e.index_number.unwrap_or(0))),
        pin => (1, i64::from(pin.unwrap_or(-1)) * 1000 + i64::from(e.index_number.unwrap_or(-1))),
    };
    let mut aired: Vec<usize> = (0..episodes.len()).collect();
    aired.sort_by(|&a, &b| {
        let (x, y) = (episodes[a], episodes[b]);
        key(x).cmp(&key(y)).then_with(|| x.sort_name.cmp(&y.sort_name)).then(x.id.cmp(&y.id))
    });
    let mut rank = vec![0; episodes.len()];
    for (at, &i) in aired.iter().enumerate() {
        rank[i] = at as i32;
    }
    // Seen on Jellyfin: seasons by SortName; a seasonless episode goes to a virtual "Season Unknown", listed last.
    let mut walk: Vec<(Uuid, Option<i32>, &str)> = seasons.iter().map(|s| (s.id, s.index_number, s.sort_name.as_str())).collect();
    walk.sort_by(|a, b| a.2.cmp(b.2).then(a.0.cmp(&b.0)));
    if episodes.iter().any(|e| e.parent_id == Some(series)) {
        walk.push((series, None, ""));
    }
    let mut listed: Vec<usize> = Vec::new();
    for (season, index, _) in walk {
        // Unnumbered episodes also belong to the unnumbered season.
        let mut members: Vec<usize> = (0..episodes.len()).filter(|&i| episodes[i].parent_id == Some(season) || episodes[i].parent_index_number == index).collect();
        if index == Some(0) {
            members.sort_by(|&a, &b| episodes[a].sort_name.cmp(&episodes[b].sort_name).then(episodes[a].id.cmp(&episodes[b].id)));
        } else {
            members.sort_by_key(|&i| rank[i]);
        }
        listed.extend(members);
    }
    // Jellyfin reverses, drops repeats and reverses back: an episode stays at its last listing.
    let mut seen = HashSet::new();
    let mut order: Vec<usize> = listed.into_iter().rev().filter(|i| seen.insert(*i)).collect();
    order.reverse();
    let mut listing = vec![None; episodes.len()];
    for (at, &i) in order.iter().enumerate() {
        listing[i] = Some(at as i32);
    }
    (0..episodes.len()).map(|i| (episodes[i].id, listing[i], rank[i])).collect()
}

/// Every episode's positions, from the seasons (children of the series) and episodes (by `series_id`) of its series.
pub fn order(items: &[Episode]) -> Vec<(Uuid, Option<i32>, i32)> {
    let mut by_series: HashMap<Uuid, (Vec<&Episode>, Vec<&Episode>)> = HashMap::new();
    for item in items.iter().filter(|i| matches!(i.kind.as_str(), "Season" | "Episode")) {
        let Some(series) = (if item.kind == "Season" { item.parent_id } else { item.series_id }) else { continue };
        let entry = by_series.entry(series).or_default();
        if item.kind == "Season" { entry.0.push(item) } else { entry.1.push(item) }
    }
    by_series.iter().flat_map(|(series, (seasons, episodes))| positions(*series, seasons, episodes)).collect()
}

/// Recomputes the order of every series that has a season or an episode matching `scope`.
pub async fn rebuild(scope: Condition) -> laravel::Result<()> {
    let scope = Item::query().filter(scope);
    let mut series: Vec<Option<Uuid>> = scope.clone().filter(Item::kind.eq("Episode")).pluck(Item::series_id).await?;
    series.extend(scope.filter(Item::kind.eq("Season")).pluck(Item::parent_id).await?);
    let series: Vec<Uuid> = series.into_iter().flatten().collect::<HashSet<_>>().into_iter().collect();
    if series.is_empty() {
        return Ok(());
    }
    let items = Item::query().filter((Item::series_id.is_in(&series) | Item::parent_id.is_in(&series)) & Item::kind.is_in(["Season", "Episode"])).get().await?;
    let current: HashMap<Uuid, (Option<i32>, Option<i32>)> = items.iter().map(|i| (i.id, (i.listing_position, i.aired_position))).collect();
    for (episode, listing, aired) in order(&items.iter().map(Episode::from).collect::<Vec<_>>()) {
        if current[&episode] != (listing, Some(aired)) {
            Item::query().filter(Item::id.eq(episode)).update().listing_position(listing).aired_position(Some(aired)).await?;
        }
    }
    Ok(())
}

