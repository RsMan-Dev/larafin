use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::{Item, Library, User};
use larafin_ids::parse_id;

pub(crate) async fn series_or_404(id: &str, user: &User) -> laravel::Result<Item> {
    let id = parse_id(id).or_abort(404)?;
    let series = Item::first_where(Item::id.eq(id) & Item::kind.eq("Series")).await?.or_abort(404)?;
    if !larafin_item_query::may_see(user, &series).await? {
        return Err(laravel::abort(404));
    }
    Ok(series)
}

/// The first of Custom, Tvdb, Imdb the series has: its key within a library.
fn presentation_key(series: &Item) -> Option<(&'static str, String)> {
    ["Custom", "Tvdb", "Imdb"].into_iter().find_map(|name| series.provider_ids.as_ref()?.get(name).filter(|v| !v.is_empty()).map(|v| (name, v.clone())))
}

/// The series sharing this one's key in its library, this one first, when the library's automatic grouping is on (true by default).
/// A series the user may not see, by its rating or tags, stays out of the group.
pub(crate) async fn grouped_series(series: &Item, user: &User) -> laravel::Result<Vec<Uuid>> {
    let (Some(library_id), Some(key)) = (series.library_id, presentation_key(series)) else { return Ok(vec![series.id]) };
    let library = Library::find(library_id).await?;
    if !library.and_then(|l| l.options).and_then(|o| o["EnableAutomaticSeriesGrouping"].as_bool()).unwrap_or(true) {
        return Ok(vec![series.id]);
    }
    let others = Item::query().filter(Item::kind.eq("Series") & Item::library_id.eq(library_id) & Item::id.ne(series.id)).get().await?;
    let mut ids = vec![series.id];
    for other in others.iter().filter(|s| presentation_key(s).is_some_and(|k| k == key)) {
        if larafin_item_query::may_see(user, other).await? {
            ids.push(other.id);
        }
    }
    Ok(ids)
}
