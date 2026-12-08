use app::jellyfin::auth::hash;
use app::jellyfin::import::run;
use laravel::db::{self, col};
use laravel::str::Uuid;
use laravel::testing::prelude::*;

/// Builds the app with a fresh SQLite file as the `jellyfin` connection; the fixture is loaded by the test.
fn jellyfin_app() -> Application {
    app_on("jellyfin-import")
}

fn jellyfin12_app() -> Application {
    app_on("jellyfin12-import")
}

fn app_on(name: &str) -> Application {
    let path = std::env::temp_dir().join(format!("{name}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}?mode=rwc", path.display());
    app::testing::configure().with_envs([("JELLYFIN_DATABASE_URL", url.as_str())]).create()
}

#[laravel::test(app = jellyfin_app)]
async fn imports_the_fixture_library(_app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin-import-config-{}", std::process::id()));
    let options = config.join("root/default/Films");
    std::fs::create_dir_all(&options)?;
    std::fs::write(options.join("options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;

    let counts = run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;

    assert_eq!(
        (counts.libraries, counts.items, counts.genres, counts.people, counts.users, counts.devices, counts.user_items),
        (1, 9, 1, 2, 1, 1, 1)
    );
    assert_eq!((counts.playlists, counts.api_keys), (1, 1));
    // Extras keep their owner and type; a video owned by nothing is not imported.
    let extras = || db::table("items").filter(col("owner_id").is_not_null()).order_by("name");
    let kinds: Vec<String> = extras().pluck("kind").await?;
    let types: Vec<String> = extras().pluck("extra_type").await?;
    let owners: Vec<Uuid> = extras().pluck("owner_id").await?;
    assert_eq!((kinds, types), (vec!["Trailer".to_string(), "Audio".into()], vec!["Trailer".to_string(), "ThemeSong".into()]));
    assert_eq!(owners[0], Uuid::parse_str("0a000000-0000-0000-0000-000000000002").unwrap());
    let movie = db::table("items").filter(col("kind").eq("Movie"));
    assert_eq!(movie.clone().value::<i32>("runtime_seconds").await?, Some(7020));
    let images: db::Json<Vec<app::models::Image>> = movie.clone().value("images").await?.expect("the film has an image");
    assert_eq!((images[0].disk.as_str(), images[0].path.as_str()), ("jellyfin", "metadata/movies/alien.jpg"));
    let media_id: i64 = movie.clone().value("media_id").await?.expect("the film has media");
    let media: app::models::Media = db::table("documents").filter(col("id").eq(media_id)).value("data").await?.expect("the film has media");
    assert_eq!(media.streams[0].time_base.as_deref(), Some("1/1000"));
    assert!(media.streams[0].is_default, "stream keys are snake_case: {:?}", media.streams[0]);
    let password = db::table("users").value::<String>("password").await?.unwrap_or_default();
    assert!(password.starts_with("$PBKDF2"));
    let policy: app::models::UserPolicy = db::table("users").value("policy").await?.expect("the user has a policy");
    assert!(policy.enable_content_deletion && !policy.enable_all_folders && policy.blocked_tags.is_empty());
    assert_eq!((policy.max_parental_rating, policy.max_parental_sub_rating), (Some(13), None));
    let configuration: app::models::UserConfiguration = db::table("users").value("configuration").await?.expect("the user has a configuration");
    assert_eq!((configuration.audio_language_preference.as_deref(), configuration.subtitle_mode.as_str()), (Some("fra"), "Smart"));
    assert_eq!(policy.enabled_folders, vec!["9d7ad6afe9afa2dab1a2f6e00ad28fa6".to_string()]);
    assert_eq!(db::table("devices").order_by("id").value::<String>("access_token").await?, Some(hash("jeton")));
    assert_eq!(db::table("user_item").value::<i32>("position_seconds").await?, Some(1234));
    assert_eq!(db::table("user_item").value::<String>("data_key").await?.as_deref(), Some("949"));
    assert_eq!(db::table("collection_item").count().await?, 1, "the missing file is skipped");
    // A playlist keeps its order, its owner and its open access; a loose video is an item as Jellyfin shows it.
    let entries: Vec<Uuid> = db::table("playlist_entries").order_by("position").pluck("item_id").await?;
    let [loose, alien] = ["0a000000-0000-0000-0000-000000000009", "0a000000-0000-0000-0000-000000000002"].map(|i| Uuid::parse_str(i).unwrap());
    assert_eq!(entries, [loose, alien]);
    assert_eq!(db::table("playlist_users").value::<bool>("is_owner").await?, Some(true));
    assert_eq!(db::table("items").filter(col("kind").eq("Playlist")).value::<bool>("open_access").await?, Some(true));
    // The API key is the administrator's, found by its own hash.
    assert!(db::table("devices").filter(col("access_token").eq(hash("cle-de-test-0123456789"))).exists().await?);
    // Display preferences are joined back from Jellyfin's three tables.
    let prefs: db::Json<serde_json::Value> = db::table("display_preferences").filter(col("key").eq("usersettings")).value("value").await?.expect("the user's settings are kept");
    assert_eq!((prefs.0["scroll_direction"].as_str(), prefs.0["show_sidebar"].as_bool()), (Some("Vertical"), Some(false)));
    let custom = &prefs.0["custom_prefs"];
    assert_eq!((custom["homesection0"].as_str(), custom["homesection1"].as_str(), custom["enableBackdrops"].as_str()), (Some("resume"), Some("latestmedia"), Some("True")));
    // Two credit rows of one name in any case make one person, under the id of Jellyfin's Person item.
    let people: Vec<Uuid> = db::table("item_person").pluck("person_id").await?;
    assert_eq!(people, vec![Uuid::parse_str("0e000000-0000-0000-0000-000000000001").unwrap(); 2]);
    let names: Vec<String> = db::table("people").order_by("name").pluck("name").await?;
    assert_eq!(names, ["Lance Henriksen", "Sigourney Weaver"]);

    db::table("user_item").update(db::values! { position_seconds: 600, played: true }).await?;
    let exported = app::jellyfin::export::run().await?;
    assert_eq!((exported.updated, exported.inserted), (1, 0));
    let data = db::table("UserData").connection("jellyfin");
    assert_eq!(data.clone().value::<i64>("PlaybackPositionTicks").await?, Some(6_000_000_000));
    data.clone().delete().await?;
    assert_eq!(app::jellyfin::export::run().await?.inserted, 1);
    assert_eq!(data.value::<bool>("Played").await?, Some(true));
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("jellyfin-import-{}.sqlite", std::process::id())));
    Ok(())
}

#[laravel::test(app = jellyfin12_app)]
async fn imports_jellyfin_12_original_language_and_tracks(_app: Application) -> laravel::Result<()> {
    // Jellyfin 12 adds OriginalLanguage and IsOriginal to the 10.11 tables of the fixture.
    db::connection("jellyfin")?.query(concat!(
        include_str!("fixtures/jellyfin.sql"),
        r#"ALTER TABLE "BaseItems" ADD COLUMN "OriginalLanguage" TEXT; ALTER TABLE "MediaStreamInfos" ADD COLUMN "IsOriginal" INTEGER NOT NULL DEFAULT 0;"#,
        r#"UPDATE "BaseItems" SET "OriginalLanguage" = 'en' WHERE "Name" = 'Alien'; UPDATE "MediaStreamInfos" SET "IsOriginal" = 1;"#,
    )).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin12-import-config-{}", std::process::id()));
    std::fs::create_dir_all(config.join("root/default/Films"))?;
    std::fs::write(config.join("root/default/Films/options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;
    let movie = db::table("items").filter(col("kind").eq("Movie"));
    assert_eq!(movie.clone().value::<String>("original_language").await?.as_deref(), Some("en"));
    let media_id: i64 = movie.clone().value("media_id").await?.expect("the film has media");
    let media: app::models::Media = db::table("documents").filter(col("id").eq(media_id)).value("data").await?.expect("the film has media");
    assert!(media.streams[0].is_original);
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("jellyfin12-import-{}.sqlite", std::process::id())));
    Ok(())
}
