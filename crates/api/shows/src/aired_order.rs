use std::cmp::Ordering;

use larafin_db::Item;

/// The episode's aired season: where it airs after or before, else its own season.
fn aired_season(e: &Item) -> Option<i32> {
    e.airs_after_season.or(e.airs_before_season).or(e.parent_index_number)
}

/// Jellyfin's AiredEpisodeOrderComparer: a numbered season's episodes, a special placed by its airs fields.
pub(crate) fn aired_order(x: &Item, y: &Item) -> Ordering {
    match (x.parent_index_number == Some(0), y.parent_index_number == Some(0)) {
        (true, true) => {
            let key = |e: &Item| {
                let after = if e.airs_after_season.is_some() { 1_000_000 } else { 0 };
                let season = i64::from(e.airs_after_season.or(e.airs_before_season).unwrap_or(0));
                season * 1_000_000_000 + after + i64::from(e.airs_before_episode.unwrap_or(0)) * 1000 + i64::from(e.index_number.unwrap_or(0))
            };
            key(x).cmp(&key(y)).then_with(|| x.sort_name.cmp(&y.sort_name))
        }
        (false, false) => {
            let key = |e: &Item| i64::from(aired_season(e).unwrap_or(-1)) * 1000 + i64::from(e.index_number.unwrap_or(-1));
            key(x).cmp(&key(y)).then_with(|| x.premiere_date.cmp(&y.premiere_date))
        }
        (false, true) => normal_before_special(x, y),
        (true, false) => normal_before_special(y, x).reverse(),
    }
}

/// A normal episode against a special: by the special's season, then before or after its episode.
fn normal_before_special(x: &Item, y: &Item) -> Ordering {
    let y_season = y.airs_after_season.or(y.airs_before_season).unwrap_or(-1);
    let x_season = aired_season(x).unwrap_or(-1);
    if x_season != y_season {
        return x_season.cmp(&y_season);
    }
    if y.airs_after_season.is_some() {
        return Ordering::Less;
    }
    let Some(y_episode) = y.airs_before_episode else { return Ordering::Greater };
    match x.index_number {
        None => Ordering::Equal,
        Some(i) if i == y_episode => Ordering::Greater,
        Some(i) => i.cmp(&y_episode),
    }
}
