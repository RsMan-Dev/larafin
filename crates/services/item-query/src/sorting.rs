//! The order of a listing: Jellyfin's `SortBy` and `SortOrder`, as the columns and the user's own rows they sort by.
use laravel::db::{self, IntoExpr, col};

use larafin_db::{Item, User};

/// Orders `items` by Jellyfin's `SortBy` and `SortOrder` lists; a later field takes the first order when SortOrder has fewer.
pub fn order_by_sort(mut items: db::Builder<Item>, sort_by: Option<&str>, sort_order: Option<&str>, user: &User) -> db::Builder<Item> {
    let orders = larafin_media_source::csv(sort_order.unwrap_or_default());
    let descending = |i: usize| orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending");
    for (i, field) in larafin_media_source::csv(sort_by.unwrap_or_default()).iter().enumerate() {
        if *field == "Random" {
            items = items.order_by(db::random());
        } else {
            for key in sort_keys(field, user) {
                items = items.order_by(if descending(i) { key.desc() } else { key.asc() });
            }
        }
    }
    items
}

/// What one of Jellyfin's `SortBy` fields orders by; an unknown field orders nothing.
fn sort_keys(field: &str, user: &User) -> Vec<db::Expr> {
    // A track's album is its parent; an album answers for itself.
    let album = |c: &str| db::table("items as up").select([col(format!("up.{c}"))]).filter(col("up.kind").eq("MusicAlbum") & (col("up.id").eq(col("items.id")) | col("up.id").eq(col("items.parent_id")))).limit(1).into_expr();
    let mine = |c: &str| db::table("user_item").select([col(c).max()]).filter(col("user_item.item_id").eq(col("items.id")) & col("user_item.user_id").eq(user.id)).into_expr();
    vec![match field {
        "SortName" | "Name" => col("sort_name").into_expr(),
        "DateCreated" => col("created_at").into_expr(),
        // Jellyfin dates an item without premiere by its year.
        "PremiereDate" => return vec![col("year").into_expr(), col("premiere_date").into_expr()],
        "ProductionYear" => col("year").into_expr(),
        "CommunityRating" => col("community_rating").into_expr(),
        "CriticRating" => col("critic_rating").into_expr(),
        "OfficialRating" => col("official_rating").into_expr(),
        // Jellyfin orders by exact ticks; the seconds stay first for items without them.
        "Runtime" => return vec![col("runtime_seconds").into_expr(), col("duration_ticks").into_expr()],
        "IndexNumber" => col("index_number").into_expr(),
        "ParentIndexNumber" => col("parent_index_number").into_expr(),
        "Artist" => col("artists->[0]").into_expr(),
        "Album" => album("sort_name"),
        "AlbumArtist" => album("album_artist_list->[0]"),
        // shortcut: plays recorded on an alternate version are not counted; join the versions if clients mind.
        "DatePlayed" => mine("last_played_at"),
        "PlayCount" => mine("play_count"),
        "IsFavoriteOrLiked" => mine("is_favorite"),
        _ => return Vec::new(),
    }]
}
