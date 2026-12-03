use app::models::{Item, Library};
use app::scan::scan;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-{}", std::process::id()))
}

/// Builds the app on a fresh media folder holding one movie and one episode.
fn scan_app() -> Application {
    let root = root();
    let _ = std::fs::remove_dir_all(&root);
    for file in ["movies/Alien (1979)/Alien.mkv", "movies/Heat (1995)/Heat.mkv", "tv/Show/Season 1/Show - S01E02 - Pilot.mkv"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), b"").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe")]).create()
}

#[laravel::test(app = scan_app)]
async fn scans_new_and_removed_files(_app: Application) -> laravel::Result<()> {
    let films = create!(Library { name: "Films", kind: "movies", paths: json!(["movies"]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: json!(["tv"]) }).await?;

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 2);
    let movie = Item::query().filter(Item::kind.eq("Movie") & Item::name.eq("Alien")).first_or_fail().await?;
    assert_eq!((movie.name.as_str(), movie.year), ("Alien", Some(1979)));

    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 1);
    let series = Item::query().filter(Item::kind.eq("Series")).first_or_fail().await?;
    assert_eq!(series.name, "Show");
    let season = Item::query().filter(Item::kind.eq("Season")).first_or_fail().await?;
    assert_eq!(season.index_number, Some(1));
    let episode = Item::query().filter(Item::kind.eq("Episode")).first_or_fail().await?;
    assert_eq!((episode.name.as_str(), episode.index_number), ("Pilot", Some(2)));

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);

    std::fs::remove_file(root().join("movies/Alien (1979)/Alien.mkv"))?;
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.removed, 1);
    assert_eq!(Item::query().filter(Item::kind.eq("Movie")).get().await?.len(), 1);

    // An unmounted share: the folder exists but is empty, nothing is removed.
    std::fs::remove_dir_all(root().join("tv"))?;
    std::fs::create_dir_all(root().join("tv"))?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.removed, 0);
    assert_eq!(Item::query().filter(Item::kind.eq("Episode")).get().await?.len(), 1);

    std::fs::remove_dir_all(root())?;
    Ok(())
}
