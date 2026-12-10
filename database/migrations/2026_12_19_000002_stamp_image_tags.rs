use laravel::db::{Driver, Json, Transaction};
use laravel::str::Uuid;

use crate::models::Image;

/// Images saved before `tag` was stored get it now, computed once instead of on every read.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let pg = tx.driver() == Driver::Postgres;
    let lists = [
        ("SELECT id, images FROM items WHERE images IS NOT NULL", if pg { "UPDATE items SET images = $1 WHERE id = $2" } else { "UPDATE items SET images = ? WHERE id = ?" }),
        ("SELECT id, images FROM people WHERE images IS NOT NULL", if pg { "UPDATE people SET images = $1 WHERE id = $2" } else { "UPDATE people SET images = ? WHERE id = ?" }),
    ];
    for (select, update) in lists {
        for row in tx.query(select).select().await? {
            // A corrupt column is read as empty everywhere else, so it is left as it is here.
            let Ok(Json(mut images)) = row.try_get::<Json<Vec<Image>>>("images") else { continue };
            if images.iter().all(|i| i.tag.is_some()) {
                continue;
            }
            images.iter_mut().for_each(Image::stamp);
            tx.query(update).bind(Json(images)).bind(row.try_get::<Uuid>("id")?).statement().await?;
        }
    }
    let update = if pg { "UPDATE users SET image = $1 WHERE id = $2" } else { "UPDATE users SET image = ? WHERE id = ?" };
    for row in tx.query("SELECT id, image FROM users WHERE image IS NOT NULL").select().await? {
        let Ok(Json(mut image)) = row.try_get::<Json<Image>>("image") else { continue };
        if image.tag.is_none() {
            image.stamp();
            tx.query(update).bind(Json(image)).bind(row.try_get::<Uuid>("id")?).statement().await?;
        }
    }
    Ok(())
}
