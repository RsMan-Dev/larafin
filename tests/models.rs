use app::models::{Genre, Item, Library};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn an_episode_loads_its_genres(_app: Application) -> laravel::Result<()> {
    let library = create!(Library {
        name: "TV",
        kind: "tvshows",
        paths: laravel::db::Json(vec!["/media/tv".into()]),
    })
    .await?;
    let series = create!(Item {
        library_id: library.id,
        kind: "Series",
        name: "Severance",
        sort_name: "Severance",
    })
    .await?;
    let episode = create!(Item {
        library_id: library.id,
        parent_id: series.id,
        series_id: series.id,
        kind: "Episode",
        name: "Good News About Hell",
        sort_name: "Good News About Hell",
        index_number: 1,
        parent_index_number: 1,
    })
    .await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    episode.genres().attach(&drama).await?;

    let episode = Item::query()
        .with(Item::genres)
        .find_or_fail(episode.id)
        .await?;

    assert_eq!(episode.genres[0].name, "Drama");

    Ok(())
}
