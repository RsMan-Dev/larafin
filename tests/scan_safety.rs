use app::models::{Item, Library, Person};
use app::scan::scan;
use laravel::model::create;
use laravel::testing::prelude::*;

fn root(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-safety-{}-{name}", std::process::id()))
}

/// A media folder `name` holding the files given as (path, content), and a fake ffprobe.
fn media_app(name: &str, files: &[(&str, &str)]) -> Application {
    let root = root(name);
    let _ = std::fs::remove_dir_all(&root);
    for &(file, content) in files {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), content).unwrap();
    }
    let probe = root.join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\"}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", probe.to_str().unwrap())]).create()
}

fn two_roots_app() -> Application {
    media_app("roots", &[("tv/Alpha/Season 1/Alpha S01E01.mkv", ""), ("tv2/Show/Season 1/Show S01E01.mkv", ""), ("tv2/Show/season01-poster.jpg", "")])
}

#[laravel::test(app = two_roots_app)]
async fn a_vanished_root_keeps_its_items_and_season_pictures(_app: Application) -> laravel::Result<()> {
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into(), "tv2".into()]) }).await?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 2);
    let season = || async { Item::query().filter(Item::kind.eq("Season") & Item::path.is_null()).get().await.map(|s| s.into_iter().filter(|s| s.images.as_ref().is_some_and(|i| !i.0.is_empty())).count()) };
    assert_eq!(season().await?, 1);

    let (on, off) = (root("roots").join("tv2"), root("roots").join("tv2-off"));
    std::fs::rename(&on, &off).unwrap();
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.removed, 0);
    assert_eq!(season().await?, 1, "an unmounted share keeps its season pictures");

    std::fs::rename(&off, &on).unwrap();
    let counts = scan(&shows, "/nonexistent/ffprobe").await?;
    assert_eq!((counts.added, counts.removed), (0, 0));
    assert_eq!(Item::query().filter(Item::kind.eq("Episode")).count().await?, 2);
    Ok(())
}

fn casings_app() -> Application {
    let nfo = |name: &str| format!("<movie><title>{name}</title><actor><name>John Doe</name></actor><actor><name>JOHN DOE</name></actor></movie>");
    let (a, b) = (nfo("A"), nfo("B"));
    let files = [("movies/A (2000)/A (2000).mkv", ""), ("movies/A (2000)/movie.nfo", a.as_str()), ("movies/B (2001)/B (2001).mkv", ""), ("movies/B (2001)/movie.nfo", b.as_str())];
    media_app("casings", &files)
}

#[laravel::test(app = casings_app)]
async fn two_casings_of_an_actor_are_one_person(_app: Application) -> laravel::Result<()> {
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 2);
    assert_eq!(Person::query().count().await?, 1);
    Ok(())
}
