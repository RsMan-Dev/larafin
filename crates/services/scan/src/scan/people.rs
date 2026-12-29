//! Linking an item to its people, in order: the cast of a NFO, and people of any kind, created when not yet known.

use std::collections::HashMap;

use laravel::db;
use laravel::model::joined;
use laravel::str::Uuid;

use larafin_db::name_id::name_id;
use larafin_db::{Item, ItemPerson, Person};

/// Links the actors of a NFO in their order.
pub(crate) async fn attach_cast(item: &Item, actors: &[(String, Option<String>)]) -> laravel::Result<()> {
    let people: Vec<_> = actors.iter().map(|(name, role)| (name.clone(), "Actor", role.clone())).collect();
    attach_people(item, &people).await
}

/// Links people of any kind in their order, as (name, kind, role), creating the people not yet known: four queries for
/// the whole list, where a lookup, a create and an attach per person made sixty for a film of twenty.
pub async fn attach_people(item: &Item, actors: &[(String, &'static str, Option<String>)]) -> laravel::Result<()> {
    if actors.is_empty() {
        return Ok(());
    }
    // A person's id ignores case: "John Doe" and "JOHN DOE" are one person, kept under the first spelling met.
    let mut names: HashMap<Uuid, &str> = HashMap::new();
    for (name, _, _) in actors.iter().rev() {
        names.insert(name_id("Person", name), name);
    }
    let ids: Vec<Uuid> = names.keys().copied().collect();
    let known: Vec<Uuid> = Person::query().filter(Person::id.is_in(ids.clone())).pluck(Person::id).await?;
    let missing: Vec<Uuid> = ids.iter().copied().filter(|id| !known.contains(id)).collect();
    if !missing.is_empty() {
        db::table("people").insert_or_ignore(missing.iter().map(|id| { let name = names[id]; db::values! { id: *id, name: name, sort_name: name.to_ascii_lowercase(), search_name: larafin_db::Item::search_key(name) } }).collect::<Vec<_>>()).await?;
        // A bulk insert fires no model event: an external search engine learns of the new people here.
        laravel::search::sync(Person::query().filter(Person::id.is_in(missing))).await?;
    }
    let people: HashMap<Uuid, Person> = Person::query().filter(Person::id.is_in(ids)).get().await?.into_iter().map(|p| (p.id, p)).collect();
    let cast: Vec<_> = actors
        .iter()
        .enumerate()
        .filter_map(|(i, (name, kind, role))| Some((people.get(&name_id("Person", name))?, joined!(ItemPerson { kind: kind.to_string(), role: role.clone(), position: i as i32 }))))
        .collect();
    item.people().attach(cast).await?;
    laravel::search::sync(item).await
}
