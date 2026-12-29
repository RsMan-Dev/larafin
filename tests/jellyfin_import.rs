use app::models::LazyJson;
use app::jellyfin::auth::hash;
use app::jellyfin::import::run;
use laravel::db::{self, col};
use laravel::storage;
use laravel::str::Uuid;
use laravel::testing::prelude::*;

/// Builds the app with a fresh SQLite file as the `jellyfin` connection; the fixture is loaded by the test.
fn jellyfin_app() -> Application {
    app_on("jellyfin-import")
}

fn jellyfin12_app() -> Application {
    app_on("jellyfin12-import")
}

fn locks_app() -> Application {
    app_on("jellyfin12-locks")
}

fn metadata_app() -> Application {
    app_on("jellyfin12-metadata")
}

fn app_on(name: &str) -> Application {
    // One file per app: tests run in parallel, and one removed the file another was reading.
    static APPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let app = APPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("{name}-{}-{app}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}?mode=rwc", path.display());
    app::testing::configure().with_envs([("JELLYFIN_DATABASE_URL", url.as_str())]).create()
}

/// A Jellyfin client stays signed in across the import: its device token, an API key and its password, as 10.11 stores them.
#[laravel::test(app = jellyfin_app)]
async fn imported_sessions_stay_signed_in(app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin-auth-config-{}", std::process::id()));
    std::fs::create_dir_all(&config)?;
    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;

    let header = |token: &str| format!("MediaBrowser Token=\"{token}\"");
    app.get("/Users/Me").header("authorization", header("jeton")).await.assert_ok().assert_json_path("Name", "alice");
    app.get("/Users/Me").header("authorization", header("cle-de-test-0123456789")).await.assert_ok();
    app.get("/Users/Me").header("authorization", header("inconnu")).await.assert_unauthorized();
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    app.post("/Users/AuthenticateByName").header("authorization", auth).json(serde_json::json!({ "Username": "alice", "Pw": "s3cret-pass" })).await.assert_ok();
    Ok(())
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
    let extras = || db::table("items").filter(col("owner_id").is_not_null()).order_by(col("extra_type").desc());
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
    assert_eq!(db::table("user_item").value::<i64>("position_ms").await?, Some(1_234_500));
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

    db::table("user_item").update(db::values! { position_ms: 600_000, played: true }).await?;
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

fn jellyfin_accounts_app() -> Application {
    app_on("jellyfin-accounts")
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct UserAccount {
    Id: String,
    Username: String,
    Password: Option<String>,
    LastLoginDate: Option<String>,
    LastActivityDate: Option<String>,
    EnableUserPreferenceAccess: i64,
    InvalidLoginAttemptCount: i64,
    LoginAttemptsBeforeLockout: Option<i64>,
    MaxActiveSessions: i64,
    RemoteClientBitrateLimit: Option<i64>,
    MaxParentalRatingScore: Option<i64>,
    MaxParentalRatingSubScore: Option<i64>,
    SyncPlayAccess: i64,
    AudioLanguagePreference: Option<String>,
    SubtitleLanguagePreference: Option<String>,
    CastReceiverId: Option<String>,
    SubtitleMode: i64,
    PlayDefaultAudioTrack: i64,
    DisplayCollectionsView: i64,
    DisplayMissingEpisodes: i64,
    EnableLocalPassword: i64,
    HidePlayedInLatest: i64,
    RememberAudioSelections: i64,
    RememberSubtitleSelections: i64,
    EnableNextEpisodeAutoPlay: i64,
    AuthenticationProviderId: String,
    PasswordResetProviderId: String,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct Permission {
    UserId: Option<String>,
    Kind: i64,
    Value: i64,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct Preference {
    UserId: Option<String>,
    Kind: i64,
    Value: String,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct Schedule {
    UserId: String,
    DayOfWeek: i64,
    StartHour: f64,
    EndHour: f64,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct ApiKey {
    DateCreated: String,
    DateLastActivity: String,
    Name: String,
    AccessToken: String,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct DisplayRow {
    UserId: String,
    ItemId: String,
    Client: String,
    ShowSidebar: i64,
    ShowBackdrop: i64,
    ScrollDirection: i64,
    IndexBy: Option<i64>,
    SkipForwardLength: i64,
    SkipBackwardLength: i64,
    ChromecastVersion: i64,
    EnableNextVideoInfoOverlay: i64,
    DashboardTheme: Option<String>,
    TvHome: Option<String>,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct HomeRow {
    DisplayPreferencesId: i64,
    Order: i64,
    Type: i64,
}

#[allow(non_snake_case)]
#[derive(Debug, PartialEq, db::FromRow)]
struct CustomRow {
    Client: String,
    ItemId: String,
    Key: String,
    UserId: String,
    Value: Option<String>,
}

async fn rows<T: db::FromRow>(table: &str) -> laravel::Result<Vec<T>> {
    db::table(table).connection("jellyfin").get().await
}

/// Each row of `before` is in `after`, rows compared as Jellyfin stores them.
fn kept<T: PartialEq + std::fmt::Debug>(before: &[T], after: &[T]) {
    for row in before {
        assert!(after.contains(row), "{row:?} is not back in {after:?}");
    }
}

/// The dates of an account, compared on their first 19 characters.
fn short_user(mut u: UserAccount) -> UserAccount {
    u.LastLoginDate = u.LastLoginDate.map(|d| d.chars().take(19).collect());
    u.LastActivityDate = u.LastActivityDate.map(|d| d.chars().take(19).collect());
    u
}

fn short_key(mut k: ApiKey) -> ApiKey {
    k.DateCreated = k.DateCreated.chars().take(19).collect();
    k.DateLastActivity = k.DateLastActivity.chars().take(19).collect();
    k
}

/// Each home section by the item of its display preferences, since their ids change when written again.
async fn homes() -> laravel::Result<Vec<(String, i64, i64)>> {
    let items: std::collections::HashMap<i64, String> = db::table("DisplayPreferences").connection("jellyfin").select(["Id", "ItemId"]).get::<(i64, String)>().await?.into_iter().collect();
    let homes: Vec<HomeRow> = rows("HomeSection").await?;
    Ok(homes.into_iter().map(|h| (items[&h.DisplayPreferencesId].clone(), h.Order, h.Type)).collect())
}

#[laravel::test(app = jellyfin_accounts_app)]
async fn exports_the_accounts_back_to_jellyfin(_app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin-accounts-config-{}", std::process::id()));
    std::fs::create_dir_all(config.join("root/default/Films"))?;
    std::fs::write(config.join("root/default/Films/options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;

    // The import keeps the access schedule in alice's policy.
    let policy: app::models::UserPolicy = db::table("users").value("policy").await?.expect("the user has a policy");
    let schedule = &policy.access_schedules[0];
    assert_eq!((policy.access_schedules.len(), schedule.day_of_week.as_str(), schedule.start_hour, schedule.end_hour), (1, "Weekday", 18.0, 22.5));

    let users: Vec<UserAccount> = rows("Users").await?;
    let users: Vec<UserAccount> = users.into_iter().map(short_user).collect();
    let permissions: Vec<Permission> = rows::<Permission>("Permissions").await?.into_iter().filter(|p| p.UserId.is_some()).collect();
    let preferences: Vec<Preference> = rows("Preferences").await?;
    let schedules: Vec<Schedule> = rows("AccessSchedules").await?;
    let keys: Vec<ApiKey> = rows("ApiKeys").await?;
    let keys: Vec<ApiKey> = keys.into_iter().map(short_key).collect();
    let displays: Vec<DisplayRow> = rows("DisplayPreferences").await?;
    let home_sections = homes().await?;
    let customs: Vec<CustomRow> = rows("CustomItemDisplayPreferences").await?;
    for table in ["Users", "Permissions", "Preferences", "AccessSchedules", "ApiKeys", "DisplayPreferences", "HomeSection", "CustomItemDisplayPreferences"] {
        db::table(table).connection("jellyfin").delete().await?;
    }
    // An account Jellyfin made on its own, that larafin does not have, must be gone after the export.
    db::connection("jellyfin")?.query(r#"INSERT INTO "Users" ("Id", "Username") VALUES ('0d000000-0000-0000-0000-0000000000ff', 'intrus'); INSERT INTO "Permissions" ("UserId", "Kind", "Value") VALUES ('0d000000-0000-0000-0000-0000000000ff', 0, 1);"#).unprepared().await?;

    let counts = app::jellyfin::export::run().await?;
    assert_eq!((counts.users, counts.api_keys, counts.display_preferences), (1, 1, 1));
    assert!(!db::table("Users").connection("jellyfin").filter(col("Username").eq("intrus")).exists().await?, "the account larafin does not have is removed");
    assert!(!db::table("Permissions").connection("jellyfin").filter(col("UserId").eq("0d000000-0000-0000-0000-0000000000ff")).exists().await?);

    let after_users: Vec<UserAccount> = rows("Users").await?;
    kept(&users, &after_users.into_iter().map(short_user).collect::<Vec<_>>());
    kept(&permissions, &rows::<Permission>("Permissions").await?);
    kept(&preferences, &rows::<Preference>("Preferences").await?);
    kept(&schedules, &rows::<Schedule>("AccessSchedules").await?);
    let after_keys: Vec<ApiKey> = rows("ApiKeys").await?;
    kept(&keys, &after_keys.into_iter().map(short_key).collect::<Vec<_>>());
    kept(&displays, &rows::<DisplayRow>("DisplayPreferences").await?);
    kept(&home_sections, &homes().await?);
    kept(&customs, &rows::<CustomRow>("CustomItemDisplayPreferences").await?);
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("jellyfin-accounts-{}.sqlite", std::process::id())));
    Ok(())
}

#[laravel::test(app = jellyfin12_app)]
async fn imports_jellyfin_12_original_language_and_tracks(_app: Application) -> laravel::Result<()> {
    // Jellyfin 12 adds OriginalLanguage and IsOriginal to the 10.11 tables of the fixture.
    db::connection("jellyfin")?.query(concat!(
        include_str!("fixtures/jellyfin.sql"),
        r#"ALTER TABLE "BaseItems" ADD COLUMN "OriginalLanguage" TEXT; ALTER TABLE "MediaStreamInfos" ADD COLUMN "IsOriginal" INTEGER NOT NULL DEFAULT 0;"#,
        r#"UPDATE "BaseItems" SET "OriginalLanguage" = 'en' WHERE "Name" = 'Alien'; UPDATE "MediaStreamInfos" SET "IsOriginal" = 1;"#,
        r#"ALTER TABLE "MediaStreamInfos" ADD COLUMN "DvVersionMajor" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "DvVersionMinor" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "DvProfile" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "DvLevel" INTEGER;"#,
        r#"ALTER TABLE "MediaStreamInfos" ADD COLUMN "RpuPresentFlag" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "ElPresentFlag" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "BlPresentFlag" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "DvBlSignalCompatibilityId" INTEGER;"#,
        r#"ALTER TABLE "MediaStreamInfos" ADD COLUMN "Hdr10PlusPresentFlag" INTEGER; ALTER TABLE "MediaStreamInfos" ADD COLUMN "CodecTag" TEXT; UPDATE "MediaStreamInfos" SET "DvProfile" = 5, "RpuPresentFlag" = 1, "BlPresentFlag" = 1, "DvBlSignalCompatibilityId" = 0;"#,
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
    assert_eq!((media.streams[0].dv_profile, media.streams[0].dv_bl_signal_compatibility_id), (Some(5), Some(0)), "Dolby Vision columns are kept");
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("jellyfin12-import-{}.sqlite", std::process::id())));
    Ok(())
}

#[laravel::test(app = locks_app)]
async fn round_trips_the_locks(_app: Application) -> laravel::Result<()> {
    // Jellyfin 12 adds IsLocked and BaseItemMetadataFields to the fixture; Alien is locked on Name and Overview (fields 5 and 6).
    db::connection("jellyfin")?.query(concat!(
        include_str!("fixtures/jellyfin.sql"),
        r#"ALTER TABLE "BaseItems" ADD COLUMN "IsLocked" INTEGER NOT NULL DEFAULT 0; CREATE TABLE "BaseItemMetadataFields" ("Id" INTEGER NOT NULL, "ItemId" TEXT NOT NULL, PRIMARY KEY ("Id","ItemId"));"#,
        r#"UPDATE "BaseItems" SET "IsLocked" = 1 WHERE "Name" = 'Alien'; INSERT INTO "BaseItemMetadataFields" ("Id", "ItemId") SELECT 5, "Id" FROM "BaseItems" WHERE "Name" = 'Alien' UNION ALL SELECT 6, "Id" FROM "BaseItems" WHERE "Name" = 'Alien';"#,
    )).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin12-locks-config-{}", std::process::id()));
    std::fs::create_dir_all(config.join("root/default/Films"))?;
    std::fs::write(config.join("root/default/Films/options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;
    let mut alien = app::models::Item::first_where(app::models::Item::name.eq("Alien")).await?.expect("the film is imported");
    assert_eq!((alien.lock_data, alien.locked_fields.as_ref().map(|f| f.value().clone())), (true, Some(vec!["Name".to_owned(), "Overview".to_owned()])));

    alien.update().lock_data(false).locked_fields(Some(LazyJson::from(vec!["Genres".to_owned()]))).await?;
    let counts = app::jellyfin::export::run().await?;
    assert!(counts.locks > 0, "our items are written with their locks");
    let jellyfin_id: String = db::table("BaseItems").connection("jellyfin").filter(col("Name").eq("Alien")).value("Id").await?.expect("the film is in Jellyfin");
    assert_eq!(db::table("BaseItems").connection("jellyfin").filter(col("Name").eq("Alien")).value::<i64>("IsLocked").await?, Some(0));
    let fields: Vec<i64> = db::table("BaseItemMetadataFields").connection("jellyfin").filter(col("ItemId").eq(jellyfin_id.as_str())).pluck("Id").await?;
    assert_eq!(fields, vec![1]);
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("jellyfin12-locks-{}.sqlite", std::process::id())));
    Ok(())
}

#[laravel::test(app = metadata_app)]
async fn round_trips_edited_metadata(_app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin12-metadata-config-{}", std::process::id()));
    let pilot_id = "0a000000-0000-0000-0000-000000000005";
    db::table("BaseItems").connection("jellyfin").filter(col("Id").eq(pilot_id)).update(db::values! { Data: r#"{"AirsBeforeSeasonNumber":2,"IndexNumberEnd":3}"# }).await?;
    std::fs::create_dir_all(config.join("root/default/Films"))?;
    std::fs::write(config.join("root/default/Films/options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;
    let mut pilot = app::models::Item::first_where(app::models::Item::name.eq("Pilot")).await?.expect("the episode is imported");
    assert_eq!(pilot.airs_before_season, Some(2), "where a special airs comes from Jellyfin's Data JSON");
    assert_eq!(pilot.index_number_end, Some(3), "so does the last episode of a multi-episode file");
    pilot.update().airs_after_season(Some(1)).await?;
    let mut alien = app::models::Item::first_where(app::models::Item::name.eq("Alien")).await?.expect("the film is imported");
    let horror = laravel::model::create!(app::models::Genre { name: "Horreur" }).await?;
    alien.genres().attach(&horror).await?;
    let providers = std::collections::BTreeMap::from([("Imdb".to_owned(), "tt0078748".to_owned())]);
    alien.update().name("Alien (1979)".to_owned()).overview(Some("x".to_owned())).official_rating(Some("R".to_owned())).tags(Some(LazyJson::from(vec!["culte".to_owned()]))).studios(Some(LazyJson::from(vec!["Fox".to_owned()]))).provider_ids(Some(LazyJson::from(providers))).refreshed_at(Some("2026-01-02T03:04:05Z".parse::<laravel::time::Timestamp>().unwrap())).await?;
    let counts = app::jellyfin::export::run().await?;
    assert!(counts.metadata > 0, "our items are written with their metadata");
    let id: String = db::table("BaseItems").connection("jellyfin").filter(col("Name").eq("Alien (1979)")).value("Id").await?.expect("the film is in Jellyfin");
    let base = |column: &str| db::table("BaseItems").connection("jellyfin").filter(col("Id").eq(id.as_str())).value::<String>(column);
    assert_eq!(base("Overview").await?, Some("x".to_owned()));
    assert_eq!(base("OfficialRating").await?, Some("R".to_owned()));
    assert_eq!(base("Tags").await?, Some("culte".to_owned()));
    assert_eq!(base("DateLastRefreshed").await?, Some("2026-01-02 03:04:05.0000000".to_owned()), "the next scan does not refresh it again");
    let imdb = db::table("BaseItemProviders").connection("jellyfin").filter(col("ItemId").eq(id.as_str()) & col("ProviderId").eq("Imdb")).value::<String>("ProviderValue").await?;
    assert_eq!(imdb, Some("tt0078748".to_owned()));
    let horror_id: String = db::table("ItemValues").connection("jellyfin").filter(col("Type").eq(2) & col("Value").eq("Horreur")).value("ItemValueId").await?.expect("the genre is written");
    let linked: Vec<String> = db::table("ItemValuesMap").connection("jellyfin").filter(col("ItemId").eq(id.as_str())).pluck("ItemValueId").await?;
    assert!(linked.contains(&horror_id), "Alien is linked to Horreur");
    let data: String = db::table("BaseItems").connection("jellyfin").filter(col("Id").eq(pilot_id)).value("Data").await?.expect("the episode keeps its Data");
    let data: serde_json::Value = serde_json::from_str(&data)?;
    assert_eq!((data["AirsBeforeSeasonNumber"].as_i64(), data["AirsAfterSeasonNumber"].as_i64(), data["IndexNumberEnd"].as_i64()), (Some(2), Some(1), Some(3)));
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("jellyfin12-metadata-{}.sqlite", std::process::id())));
    Ok(())
}

#[laravel::test(app = jellyfin_app)]
async fn round_trips_channel_likes(_app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin-channel-config-{}", std::process::id()));
    std::fs::create_dir_all(config.join("root/default/Films"))?;
    std::fs::write(config.join("root/default/Films/options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    run(&config, &config.join("config")).await?;

    // A channel is matched by its M3U tuner and stream; the imported user likes it.
    let user: Uuid = db::table("users").value("id").await?.expect("the user");
    let host = laravel::model::create!(app::models::TunerHost { kind: "m3u".to_owned(), url: "https://tuner.test/lineup.m3u".to_owned(), friendly_name: None, tuner_count: 1 }).await?;
    let channel = laravel::model::create!(app::models::Channel { tuner_host_id: host.id, stream_url: "https://tuner.test/stream/1".to_owned(), tvg_id: None, guide_id: None, name: "News".to_owned(), number: None, logo: None, group_title: None }).await?;
    laravel::model::create!(app::models::ChannelRating { user_id: user, channel_id: channel.id.simple().to_string(), likes: true }).await?;
    let item = app::models::name_id::channel_id(&host.kind, &host.url, &channel.stream_url, None).expect("an M3U channel").hyphenated().to_string().to_uppercase();

    app::jellyfin::export::run().await?;
    let likes: Option<bool> = db::table("UserData").connection("jellyfin").filter(col("ItemId").eq(item.as_str())).value("Likes").await?;
    assert_eq!(likes, Some(true), "the like reaches Jellyfin's user data of the channel");

    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;
    let back: Vec<bool> = db::table("channel_ratings").filter(col("channel_id").eq(channel.id.simple().to_string())).pluck("likes").await?;
    assert_eq!(back, vec![true], "the like comes back from Jellyfin");
    Ok(())
}

/// A rating of 7 reaches Jellyfin's `Rating` (and `Likes`, as 7 is at least 6.5) and comes back as 7.
#[laravel::test(app = jellyfin_app)]
async fn round_trips_the_rating(_app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let config = std::env::temp_dir().join(format!("jellyfin-rating-config-{}", std::process::id()));
    std::fs::create_dir_all(config.join("root/default/Films"))?;
    std::fs::write(config.join("root/default/Films/options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    run(&config, &config.join("config")).await?;

    db::table("user_item").update(db::values! { rating: 7.0_f64 }).await?;
    app::jellyfin::export::run().await?;
    let data = db::table("UserData").connection("jellyfin");
    let ratings: Vec<Option<f64>> = data.clone().filter(col("Rating").is_not_null()).pluck("Rating").await?;
    assert!(!ratings.is_empty() && ratings.iter().all(|r| *r == Some(7.0)), "the rating reaches Jellyfin: {ratings:?}");
    let likes: Vec<Option<bool>> = data.filter(col("Rating").is_not_null()).pluck("Likes").await?;
    assert!(likes.iter().all(|l| *l == Some(true)), "a 7 is a like: {likes:?}");

    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;
    let back: Vec<Option<f64>> = db::table("user_item").pluck("rating").await?;
    assert!(!back.is_empty() && back.iter().all(|r| *r == Some(7.0)), "the rating comes back from Jellyfin: {back:?}");
    Ok(())
}

/// The images Jellyfin keeps by name under `metadata/Genre/<folder>` come over to our disk at the same paths.
#[laravel::test(app = jellyfin_app)]
async fn copies_the_images_kept_by_name(_app: Application) -> laravel::Result<()> {
    db::connection("jellyfin")?.query(include_str!("fixtures/jellyfin.sql")).unprepared().await?;
    let _local = storage::fake("local")?;
    let config = std::env::temp_dir().join(format!("jellyfin-named-{}", std::process::id()));
    let options = config.join("root/default/Films");
    std::fs::create_dir_all(&options)?;
    std::fs::write(options.join("options.xml"), "<LibraryOptions><PathInfos><PathInfo><Path>/media/movies</Path></PathInfo></PathInfos></LibraryOptions>")?;
    let genre = config.join("metadata/Genre/Science Fiction");
    std::fs::create_dir_all(&genre)?;
    std::fs::write(genre.join("poster.jpg"), b"poster")?;

    run(&config, &config.join("config")).await?;
    std::fs::remove_dir_all(&config)?;

    assert!(storage::disk("local")?.exists("metadata/Genre/Science Fiction/poster.jpg").await?);
    Ok(())
}
