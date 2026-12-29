//! The music artists, one by name: their counts of songs and albums, as Jellyfin gives them.

use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{Item, User};
use larafin_item_resources::{ItemResource, Shape};
use larafin_json::Json;
use larafin_openapi::UseApi;
use larafin_settings::server_id;

use super::counts::{NameCounts, Tally};
use super::detail::name_detail;
use super::named::{Named, name_user_data};

/// `GET /artists/{name}`: one music artist; an unknown name is an artist without items, as Jellyfin makes one.
pub async fn artist(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>) -> laravel::Result<UseApi<Response, Json<ItemResource>>> {
    let user = choice.user(me).await?;
    let Some(mut item) = larafin_item_resources::eager(Item::query().filter(Item::kind.eq("MusicArtist") & Item::name.eq(&name)), &Shape::full(), &user).first().await? else {
        let id = larafin_db::name_id::name_id("MusicArtist", &name);
        let resource = Named { counts: NameCounts::of(Some(&Tally::new()), ""), ..Named::new("MusicArtist", id.simple().to_string(), &name, server_id(), Some(name_user_data("Artist", &name, &id.simple().to_string(), false))) };
        return Ok(Json(name_detail(resource, &name).await?).into_response().into());
    };
    // Jellyfin counts the items carrying the name as artist or album artist: the tracks, and the albums.
    let named = Item::artists.json_contains(name.as_str()) | Item::album_artist_list.json_contains(name.as_str());
    let visible = larafin_item_query::api_access::visible(&user).await?;
    // A track also counts for the album artists of its album, as Jellyfin gives it them.
    let album_of_artist = Item::query().filter(Item::kind.eq("MusicAlbum") & Item::album_artist_list.json_contains(name.as_str()));
    let albums = Item::query().filter(Item::kind.eq("MusicAlbum") & named.clone() & visible.clone()).count().await?;
    let songs = Item::query().filter(Item::kind.eq("Audio") & (Item::artists.json_contains(name.as_str()) | Item::parent_id.is_in(album_of_artist.select_column(Item::id))) & visible).count().await?;
    let mut view = larafin_item_resources::view(std::slice::from_mut(&mut item), &user, server_id(), Shape::full()).await?;
    view.artist_counts.insert(item.id, (songs, albums));
    Ok(view.scope(|| Json(ItemResource(item)).into_response()).into())
}
