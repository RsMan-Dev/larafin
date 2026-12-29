//! What a query's `ParentId` names: the item, its kind when it is a BoxSet or a Playlist, and the library it is or lies in.
use laravel::str::Uuid;

use crate::libraries::library_of;
use crate::query::ItemQuery;
use larafin_db::{Item, Library};
use larafin_ids::parse_id;

/// What a `ParentId` names, read once: its id, its kind when it is a BoxSet or a Playlist, and the library it is or lies in.
pub struct Parent {
    pub id: Uuid,
    pub special: Vec<String>,
    pub library: Option<(Library, Option<String>)>,
}

pub async fn parent_of(id: Uuid) -> laravel::Result<Parent> {
    let (kinds, library) = tokio::try_join!(Item::query().filter(Item::id.eq(id)).pluck(Item::kind), library_of(id))?;
    Ok(Parent { id, special: kinds.into_iter().filter(|k| k == "BoxSet" || k == "Playlist").collect(), library })
}

pub(crate) async fn parent_in(query: &ItemQuery) -> laravel::Result<Option<Parent>> {
    match query.parent_id.as_deref().and_then(parse_id) {
        Some(id) => Ok(Some(parent_of(id).await?)),
        None => Ok(None),
    }
}
