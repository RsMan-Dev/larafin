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
    std::fs::create_dir_all(&root).unwrap();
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
    let season = || async { Item::query().filter(Item::kind.eq("Season") & Item::path.is_null()).get().await.map(|s| s.into_iter().filter(|s| s.images.as_ref().is_some_and(|i| !i.is_empty())).count()) };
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

/// An album by Main whose second track features Guest, and a fake ffprobe giving each file its tags.
fn music_app() -> Application {
    let app = media_app("music", &[("music/Main/Album/01 One.mp3", ""), ("music/Main/Album/02 Two.mp3", ""), ("music/Main/Album/03 Three.mp3", "")]);
    let probe = root("music").join("ffprobe.sh");
    let script = r#"#!/bin/sh
case "$*" in
  *Two*) artist=Guest ;;
  *) artist=Main ;;
esac
echo "{\"format\":{\"duration\":\"60\",\"tags\":{\"artist\":\"$artist\",\"album_artist\":\"Main\",\"album\":\"Album\"}}}""#;
    std::fs::write(&probe, script).unwrap();
    app
}

#[laravel::test(app = music_app)]
async fn removing_a_track_keeps_its_guest_artist_and_recomputes_the_album(_app: Application) -> laravel::Result<()> {
    let music = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["music".into()]) }).await?;
    let probe = root("music").join("ffprobe.sh");
    assert_eq!(scan(&music, probe.to_str().unwrap()).await?.added, 3);
    let album = || async { Item::query().filter(Item::kind.eq("MusicAlbum")).first_or_fail().await };
    assert_eq!(album().await?.runtime_seconds, Some(180));

    std::fs::remove_file(root("music").join("music/Main/Album/03 Three.mp3")).unwrap();
    assert_eq!(scan(&music, probe.to_str().unwrap()).await?.removed, 1);
    let artists: Vec<String> = Item::query().filter(Item::kind.eq("MusicArtist")).order_by(Item::name).pluck(Item::name).await?;
    assert_eq!(artists, ["Guest", "Main"], "a guest artist stays while a track names it");
    assert_eq!(album().await?.runtime_seconds, Some(120), "an album that lost a track is recomputed");

    std::fs::remove_file(root("music").join("music/Main/Album/02 Two.mp3")).unwrap();
    scan(&music, probe.to_str().unwrap()).await?;
    let artists: Vec<String> = Item::query().filter(Item::kind.eq("MusicArtist")).pluck(Item::name).await?;
    assert_eq!(artists, ["Main"], "a guest artist no track names goes");
    Ok(())
}

fn comic_app() -> Application {
    let app = media_app("comics", &[]);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(1, 1).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("001.png", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut zip, png.get_ref()).unwrap();
    let file = root("comics").join("books/Comic.cbz");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, zip.finish().unwrap().into_inner()).unwrap();
    std::fs::write(root("comics").join("books/Other.cbz"), "").unwrap();
    app
}

#[laravel::test(app = comic_app)]
async fn a_removed_book_takes_its_stored_cover_along(_app: Application) -> laravel::Result<()> {
    let books = create!(Library { name: "Books", kind: "books", paths: laravel::db::Json(vec!["books".into()]) }).await?;
    assert_eq!(scan(&books, "/nonexistent/ffprobe").await?.added, 2);
    let book = Item::query().filter(Item::name.eq("Comic")).first_or_fail().await?;
    let cover = book.images.as_ref().and_then(|i| i.first()).expect("a cover").path.clone();
    let disk = laravel::storage::disk("local")?;
    assert!(disk.exists(&cover).await?);

    std::fs::remove_file(root("comics").join("books/Comic.cbz")).unwrap();
    assert_eq!(scan(&books, "/nonexistent/ffprobe").await?.removed, 1);
    assert!(!disk.exists(&cover).await?, "the stored cover goes with its book");
    Ok(())
}

fn lone_film_app() -> Application {
    media_app("lock", &[("movies/Alien (1979)/Alien (1979).mkv", "")])
}

#[laravel::test(app = lone_film_app)]
async fn a_library_is_not_scanned_twice_at_once(_app: Application) -> laravel::Result<()> {
    use laravel::time::ToSpan;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let running = laravel::cache::lock(&format!("scan-library:{}", films.id), 1.hours())?;
    assert!(running.acquire().await?);
    app::jobs::ScanLibrary { library_id: films.id }.dispatch().await?;
    assert_eq!(Item::query().count().await?, 0, "a scan already running keeps the second one waiting");

    running.release().await?;
    app::jobs::ScanLibrary { library_id: films.id }.dispatch().await?;
    assert_eq!(Item::query().count().await?, 1);
    Ok(())
}

fn queued_app() -> Application {
    app::testing::configure().with_envs([("QUEUE_CONNECTION", "database")]).create()
}

#[laravel::test(app = queued_app)]
async fn a_library_waits_for_one_scan_only_unless_its_scan_runs(_app: Application) -> laravel::Result<()> {
    use app::jobs::scan_library::dispatch_once;
    use laravel::db::{self, col};
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into()]) }).await?;
    let waiting = || db::table("jobs").filter(col("payload").contains("ScanLibrary")).count();
    dispatch_once(films.id).await?;
    dispatch_once(films.id).await?;
    assert_eq!(waiting().await?, 1, "a burst of changes queues one scan");
    dispatch_once(shows.id).await?;
    assert_eq!(waiting().await?, 2, "another library has its own scan");
    db::table("jobs").filter(col("payload").contains(films.id.to_string())).update(db::values! { reserved_at: laravel::time::Timestamp::now() }).await?;
    dispatch_once(films.id).await?;
    assert_eq!(waiting().await?, 3, "a change during a running scan queues one more");
    Ok(())
}

fn moves_app() -> Application {
    media_app("moves", &[("movies/Alien (1979)/Alien (1979).mkv", "alien"), ("tv/Show/Season 1/Show S01E01.mkv", "pilot")])
}

#[laravel::test(app = moves_app)]
async fn a_moved_or_renamed_file_keeps_its_user_data(_app: Application) -> laravel::Result<()> {
    use app::models::{User, UserItem};
    let user = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into()]) }).await?;
    scan(&films, "/nonexistent/ffprobe").await?;
    scan(&shows, "/nonexistent/ffprobe").await?;
    for kind in ["Movie", "Episode"] {
        let item = Item::query().filter(Item::kind.eq(kind)).first_or_fail().await?;
        create!(UserItem { user_id: user.id, item_id: item.id, played: true, position_ms: 90_000_i64 }).await?;
    }

    let dir = root("moves");
    std::fs::create_dir_all(dir.join("movies/Alien")).unwrap();
    std::fs::rename(dir.join("movies/Alien (1979)/Alien (1979).mkv"), dir.join("movies/Alien/Alien (1979).mkv")).unwrap();
    std::fs::rename(dir.join("tv/Show/Season 1/Show S01E01.mkv"), dir.join("tv/Show/Season 1/Show - S01E01 - Pilot.mkv")).unwrap();
    let (moved, renamed) = (scan(&films, "/nonexistent/ffprobe").await?, scan(&shows, "/nonexistent/ffprobe").await?);
    assert_eq!((moved.added, moved.removed, renamed.added, renamed.removed), (1, 1, 1, 1));

    for kind in ["Movie", "Episode"] {
        let item = Item::query().filter(Item::kind.eq(kind)).first_or_fail().await?;
        let data = UserItem::query().filter(UserItem::item_id.eq(item.id)).first().await?.unwrap_or_else(|| panic!("the {kind} lost its user data"));
        assert!(data.played && data.position_ms == 90_000);
    }
    Ok(())
}

/// A film, and an ffprobe that fails while a `broken` file sits beside it and otherwise gives the file's size as its
/// duration in seconds.
fn flaky_probe_app() -> Application {
    let app = media_app("flaky", &[("movies/Alien (1979)/Alien (1979).mkv", "1234")]);
    let script = format!(
        "#!/bin/sh\n[ -f '{}' ] && exit 1\nfor f; do :; done\necho \"{{\\\"streams\\\":[{{\\\"index\\\":0,\\\"codec_type\\\":\\\"video\\\",\\\"codec_name\\\":\\\"h264\\\"}}],\\\"format\\\":{{\\\"duration\\\":\\\"$(wc -c < \"$f\")\\\"}}}}\"\n",
        root("flaky").join("broken").display()
    );
    std::fs::write(root("flaky").join("ffprobe.sh"), script).unwrap();
    std::fs::write(root("flaky").join("broken"), "").unwrap();
    app
}

#[laravel::test(app = flaky_probe_app)]
async fn a_file_ffprobe_failed_on_or_that_was_replaced_is_read_again(_app: Application) -> laravel::Result<()> {
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let probe = root("flaky").join("ffprobe.sh");
    let probe = probe.to_str().unwrap();
    let film = || async { Item::query().with(Item::media).filter(Item::kind.eq("Movie")).first_or_fail().await };
    assert_eq!(scan(&films, probe).await?.added, 1);
    assert!(film().await?.media_data().is_none_or(|m| m.streams.is_empty()));
    assert!(scan(&films, probe).await?.updated_ids.is_empty(), "a file still unreadable is not reported as updated");

    std::fs::remove_file(root("flaky").join("broken")).unwrap();
    assert_eq!(scan(&films, probe).await?.updated_ids.len(), 1);
    let read = film().await?;
    assert_eq!((read.media_data().map(|m| m.streams.len()), read.runtime_seconds), (Some(1), Some(4)));
    assert!(scan(&films, probe).await?.updated_ids.is_empty(), "an unchanged file is not read again");

    std::fs::write(root("flaky").join("movies/Alien (1979)/Alien (1979).mkv"), "123456789").unwrap();
    assert_eq!(scan(&films, probe).await?.updated_ids.len(), 1);
    assert_eq!(film().await?.runtime_seconds, Some(9), "a replaced file is read again");
    Ok(())
}
