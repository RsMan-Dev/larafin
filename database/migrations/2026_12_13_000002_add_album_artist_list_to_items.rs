use laravel::db::AnyTransaction;

/// An album's own artists (its `AlbumArtist`), kept apart from `artists`, the union of its tracks'; existing albums start from `artists`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("album_artist_list").nullable();
    })
    .await?;
    tx.query("UPDATE items SET album_artist_list = artists WHERE kind = 'MusicAlbum'").statement().await?;
    Ok(())
}
