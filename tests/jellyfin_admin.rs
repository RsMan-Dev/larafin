use app::models::{Item, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn an_admin_manages_users_like_the_jellyfin_dashboard(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let token = token(&app, &admin).await;
    let bob = app.post("/Users/New").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "Name": "bob", "Password": "secret" })).await;
    let id = bob.assert_ok().json()["Id"].as_str().unwrap().to_owned();
    app.get("/Users").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("1.Name", "root");
    app.post(format!("/Users/{id}/Policy")).header("authorization", format!("MediaBrowser Token=\"{}\"", token))
        .json(json!({ "IsAdministrator": true, "IsDisabled": false, "EnableContentDeletion": true })).await.assert_no_content();
    app.post(format!("/Users?userId={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "Name": "robert" })).await.assert_no_content();
    app.post(format!("/Users/Configuration?userId={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "SubtitleMode": "Always", "CastReceiverId": "6F511C87" })).await.assert_no_content();
    app.post(format!("/Users/Configuration?userId={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "SubtitleMode": "Always", "CastReceiverId": "nope" })).await.assert_no_content();
    app.get(format!("/Users/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Name", "robert")
        .assert_json_path("Policy.IsAdministrator", true).assert_json_path("Policy.EnableContentDeletion", true)
        .assert_json_path("Configuration.SubtitleMode", "Always").assert_json_path("Configuration.CastReceiverId", "6F511C87");
    let own = admin.id.simple().to_string();
    app.post(format!("/Users/{own}/Policy")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "IsAdministrator": false })).await.assert_forbidden();
    app.delete(format!("/Users/{own}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_forbidden();
    app.delete(format!("/Users/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    assert!(User::first_where(User::name.eq("robert")).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn a_plain_user_sees_only_themselves_and_cannot_create(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.get("/Users").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_count(1);
    app.post("/Users/New").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(json!({ "Name": "eve" })).await.assert_forbidden();
    Ok(())
}

fn media_app() -> Application {
    let root = std::env::temp_dir().join(format!("admin-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("movies/Alien (1979)")).unwrap();
    std::fs::create_dir_all(root.join("tv")).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = media_app)]
async fn an_admin_manages_libraries_and_browses_the_media_folders(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.get("/Environment/DirectoryContents?path=/media&includeFiles=false").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok()
        .assert_json_path("0.Path", "/media/movies").assert_json_path("1.Name", "tv");
    app.get("/Environment/ParentPath?path=/media/movies").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json(json!("/media"));
    app.post("/Environment/ValidatePath").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Path": "/media/nope" })).await.assert_not_found();
    app.get("/Environment/DirectoryContents?path=/media/../etc").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.get("/Environment/DirectoryContents").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.post("/Library/VirtualFolders?name=Films&collectionType=movies&refreshLibrary=false").header("authorization", format!("MediaBrowser Token=\"{}\"", t))
        .json(json!({ "LibraryOptions": { "EnableRealtimeMonitor": true, "PathInfos": [{ "Path": "/media/movies" }], "TypeOptions": [{ "Type": "Movie" }] } })).await.assert_no_content();
    app.post("/Library/VirtualFolders/Paths").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Name": "Films", "PathInfo": { "Path": "/media/tv" } })).await.assert_no_content();
    app.delete("/Library/VirtualFolders/Paths?name=Films&path=/media/tv").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post("/Library/VirtualFolders?name=Shows&collectionType=tvshows&paths=/media/tv,/media/movies&refreshLibrary=false").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({})).await.assert_no_content();
    app.get("/Library/VirtualFolders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("1.Locations", json!(["/media/movies", "/media/tv"]));
    app.delete("/Library/VirtualFolders?name=Shows").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post("/Library/VirtualFolders/Name?name=Films&newName=%20%20").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.post("/Library/VirtualFolders/Name?name=Films&newName=%20Cinéma%20").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Library/VirtualFolders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_json_path("0.Name", " Cinéma ");
    app.post("/Library/VirtualFolders/Name?name=%20Cinéma%20&newName=Cinéma").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Library/VirtualFolders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("0.Name", "Cinéma")
        .assert_json_path("0.Locations", json!(["/media/movies"])).assert_json_path("0.CollectionType", "movies")
        .assert_json_path("0.LibraryOptions.EnableRealtimeMonitor", true).assert_json_path("0.LibraryOptions.PathInfos.0.Path", "/media/movies")
        .assert_json_path("0.LibraryOptions.SeasonZeroDisplayName", "Specials").assert_json_path("0.LibraryOptions.CustomTagDelimiters.3", "\\")
        .assert_json_missing_path("0.LibraryOptions.PreferredMetadataLanguage").assert_json_path("0.LibraryOptions.TypeOptions.0.ImageOptions", json!([]));
    app.delete("/Library/VirtualFolders?name=Cinéma").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Library/VirtualFolders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_json_count(0);
    Ok(())
}

#[laravel::test]
async fn the_dashboard_stores_settings_and_lists_sessions_devices_and_tasks(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let config = app.get("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("MinResumePct", 5).json();
    // The defaults of Jellyfin's ServerConfiguration and the migrations that run on a fresh install.
    assert_eq!((config["MetadataOptions"].as_array().map(Vec::len), config["PluginRepositories"].as_array().map(Vec::len), config["CastReceiverApplications"].as_array().map(Vec::len)), (Some(9), Some(1), Some(2)));
    assert_eq!((&config["QuickConnectAvailable"], &config["MetadataPath"]), (&json!(true), &json!("")));
    let encoding = app.get("/System/Configuration/encoding").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!((&encoding["EncoderPreset"], encoding.get("EncoderAppPath")), (&json!("auto"), None));
    app.get("/System/Configuration/MetadataOptions/Default").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_missing_path("ItemType");
    app.get("/Auth/PasswordResetProviders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("0.Name", "Default Password Reset Provider");
    app.get("/System/Info").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("SupportsLibraryMonitor", true);
    app.post("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "MinResumePct": 7, "IsPortAuthorized": false, "MetadataPath": null })).await.assert_no_content();
    // Jellyfin authorizes its port again at every start, so a stored false never shows.
    app.get("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_json_path("MinResumePct", 7).assert_json_path("IsPortAuthorized", true).assert_json_path("MetadataPath", "");
    // Jellyfin's UpdateBrandingConfiguration takes three keys and keeps the stored splash screen file.
    app::jellyfin::api::dashboard::save("branding", &json!({ "SplashscreenLocation": "splash.png", "LoginDisclaimer": "old" })).await?;
    app.post("/System/Configuration/Branding").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "CustomCss": "body{}", "SplashscreenLocation": "x", "Other": 1 })).await.assert_no_content();
    app.get("/Branding/Css").await.assert_ok().assert_see("body{}");
    let branding = app.get("/System/Configuration/branding").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!((&branding["SplashscreenLocation"], &branding["LoginDisclaimer"], &branding["SplashscreenEnabled"]), (&json!("splash.png"), &json!(null), &json!(false)), "{branding}");
    assert!(branding.get("Other").is_none(), "{branding}");
    app.post("/System/Configuration/..").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({})).await.assert_not_found();
    app.get("/Sessions?activeWithinSeconds=960").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("0.UserName", "root");
    // As Jellyfin's in-memory sessions, a device last seen before the server started is not listed.
    let old = "2020-01-01T00:00:00Z".parse::<laravel::time::Timestamp>()?;
    create!(app::models::Device { user_id: admin.id, access_token: "old", device_id: "tv", device_name: "TV", app_name: "a", app_version: "1", last_activity_at: Some(old) }).await?;
    app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_count(1);
    app.get("/Devices").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("Items.0.Id", "d1").assert_json_missing_path("Items.0.CustomName");
    app.get("/ScheduledTasks").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("11.Key", "RefreshLibrary").assert_json_missing_path("0.IsEnabled");
    app.post("/ScheduledTasks/Running/scan").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/System/Info/Storage").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();
    for path in ["/Plugins", "/Packages", "/Repositories", "/web/ConfigurationPages", "/Auth/Keys", "/Auth/Providers", "/System/Configuration/MetadataOptions/Default"] {
        app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();
    }
    app.delete("/Devices?id=d1").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Sessions").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn an_admin_edits_an_item_and_a_user_cannot(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let item = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let path = format!("/Items/{}", item.id.simple());
    let t = token(&app, &admin).await;
    let editor = app.get(format!("{path}/MetadataEditor")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(editor["Countries"].as_array().unwrap().len() > 100 && editor["Cultures"].as_array().unwrap().len() > 400);
    assert_eq!(editor["ParentalRatingOptions"][0], json!({ "Name": "Unrated" }));
    assert!(editor["ParentalRatingOptions"][1]["RatingScore"].is_object());
    let edit = json!({ "Name": "Alien, le 8e passager", "ProductionYear": 1979, "PremiereDate": "1979-05-25T00:00:00.0000000Z",
        "Genres": ["Horreur", "SF"], "Studios": [{ "Name": "Brandywine" }], "Taglines": ["Dans l'espace…"] });
    app.post(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(edit.clone()).await.assert_no_content();
    let shown = app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!((shown["Name"].as_str(), shown["ProductionYear"].as_i64(), shown["Genres"].as_array().map(Vec::len)), (Some("Alien, le 8e passager"), Some(1979), Some(2)));
    assert_eq!(shown["Studios"][0]["Name"], "Brandywine");
    let user = User::factory().create().await?;
    let t = token(&app, &user).await;
    app.post(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(edit).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn an_admin_uploads_and_removes_an_item_image(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let item = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let (path, t) = (format!("/Items/{}/Images", item.id.simple()), token(&app, &admin).await);
    // A 1x1 PNG, base64 as jellyfin-web sends it.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    app.post(format!("{path}/Primary")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).header("content-type", "image/png").body(png).await.assert_no_content();
    app.post(format!("{path}/Primary")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).header("content-type", "image/png").body(png).await.assert_no_content();
    app.post(format!("{path}/..")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).body(png).await.assert_status(400);
    let list = app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!((list.as_array().map(Vec::len), list[0]["Width"].as_i64()), (Some(1), Some(1)));
    assert!(list[0]["Size"].as_u64() > Some(0), "{list}");
    app.get(format!("{path}/Primary")).await.assert_ok();
    app.delete(format!("{path}/Primary/0")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_count(0);

    for kind in ["Backdrop", "Backdrop"] {
        app.post(format!("{path}/{kind}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).body(png).await.assert_no_content();
    }
    let before = app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.json();
    app.post(format!("{path}/Backdrop/1/Index?newIndex=0")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let after = app.get(&path).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.json();
    assert_eq!(after[0]["ImageTag"], before[1]["ImageTag"]);
    app.get(format!("{path}/Backdrop/0/tag/Jpg/100/100/0/0")).await.assert_ok();
    app.get("/Genres/Drama/Images/Primary").await.assert_not_found();

    let users = format!("/UserImage?userId={}", admin.id.simple());
    app.get(&users).await.assert_not_found();
    app.post(&users).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).body(png).await.assert_no_content();
    app.get(&users).await.assert_ok();
    let me = app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.json();
    assert!(me["PrimaryImageTag"].is_string());
    app.delete(&users).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get(&users).await.assert_not_found();

    app.get("/Branding/Splashscreen").await.assert_not_found();
    app.post("/Branding/Splashscreen").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).body(png).await.assert_no_content();
    app.get("/Branding/Splashscreen").await.assert_ok();
    app.delete("/Branding/Splashscreen").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post("/Branding/Splashscreen").header("authorization", format!("MediaBrowser Token=\"{}\"", token(&app, &User::factory().create().await?).await)).body(png).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn the_startup_wizard_creates_the_first_admin_then_closes(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    app.get("/System/Info/Public").await.assert_ok().assert_json_path("StartupWizardCompleted", false);
    app.post("/Startup/Configuration").json(json!({ "UICulture": "fr-FR", "MetadataCountryCode": "FR" })).await.assert_no_content();
    app.get("/Startup/Configuration").await.assert_ok().assert_json_path("UICulture", "fr-FR").assert_json_path("ServerName", "Larafin");
    app.post("/Startup/User").json(json!({ "Name": "root", "Password": "password" })).await.assert_no_content();
    app.post("/Startup/Complete").await.assert_no_content();
    let admin = token(&app, &User::first_where(User::name.eq("root")).await?.unwrap()).await;
    for path in ["/Startup/User", "/Startup/FirstUser"] {
        app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).await.assert_ok().assert_json_path("Name", "root").assert_json_missing_path("Password");
    }
    app.get("/System/Info/Public").await.assert_ok().assert_json_path("StartupWizardCompleted", true);
    app.post("/Startup/User").json(json!({ "Name": "eve", "Password": "x" })).await.assert_unauthorized();
    let root = User::first_where(User::name.eq("root")).await?.unwrap();
    assert!(root.is_admin);
    let policy = root.policy.clone().unwrap_or_default();
    assert!(policy.enable_content_deletion && policy.enable_remote_control_of_other_users);
    token(&app, &root).await;
    Ok(())
}

#[laravel::test]
async fn an_api_key_is_listed_authenticates_and_is_revoked(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/Auth/Keys?app=Sonarr").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let keys = app.get("/Auth/Keys").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let key = keys["Items"][0]["AccessToken"].as_str().unwrap().to_owned();
    assert_eq!(keys["Items"][0]["AppName"], "Sonarr");
    app.get("/Devices").header("authorization", format!("MediaBrowser Token=\"{}\"", key)).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    app.delete(format!("/Auth/Keys/{key}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{}\"", key)).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn sign_ins_and_new_users_reach_the_activity_log(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/Users/New").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Name": "eve", "Password": "x" })).await.assert_ok();
    let log = app.get("/System/ActivityLog/Entries?startIndex=0&limit=1&hasUserId=true").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!((log["TotalRecordCount"].as_i64(), log["Items"][0]["Type"].as_str()), (Some(3), Some("UserCreated")));
    Ok(())
}

#[laravel::test]
async fn the_activity_log_filters_from_min_date(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/Users/New").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Name": "eve", "Password": "x" })).await.assert_ok();
    let since = |date: &str| format!("/System/ActivityLog/Entries?startIndex=0&limit=1&minDate={date}");
    app.get(since("2000-01-01T00:00:00Z")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 3);
    app.get(since("2999-01-01T00:00:00Z")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn the_activity_log_speaks_the_server_culture(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "UICulture": "fr-FR" })).await.assert_no_content();
    let t = token(&app, &admin).await;
    let log = app.get("/System/ActivityLog/Entries?startIndex=0&limit=2").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let started = log["Items"].as_array().unwrap().iter().find(|e| e["Type"] == "SessionStarted").expect("sign-in logged");
    assert_eq!(started["Name"], "root s'est connecté depuis Box");
    assert!(started["ShortOverview"].as_str().unwrap().starts_with("Adresse IP : "), "{started}");
    assert!(started.get("ItemId").is_none() && started.get("Overview").is_none());
    Ok(())
}

#[laravel::test]
async fn refused_sign_ins_and_deleted_users_reach_the_activity_log(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    app.post("/Users/AuthenticateByName").json(json!({ "Username": "root", "Pw": "wrong" })).await.assert_unauthorized();
    let t = token(&app, &admin).await;
    let bob = app.post("/Users/New").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Name": "bob", "Password": "x" })).await.assert_ok().json();
    app.delete(format!("/Users/{}", bob["Id"].as_str().unwrap())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.delete("/Devices?id=unknown").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let log = app.get("/System/ActivityLog/Entries?startIndex=0&limit=10").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    let entries = log["Items"].as_array().unwrap();
    assert!(entries.iter().all(|e| e["Type"] != "SessionEnded"));
    let failed = entries.iter().find(|e| e["Type"] == "AuthenticationFailed").expect("refused sign-in logged");
    assert_eq!((failed["Severity"].as_str(), failed["Name"].as_str()), (Some("Error"), Some("Failed login attempt from root")));
    assert!(failed["ShortOverview"].as_str().unwrap().starts_with("IP address: "), "{failed}");
    assert!(failed["UserId"].is_string(), "{failed}");
    assert_eq!(entries[0]["Type"], "UserDeleted");
    Ok(())
}

#[laravel::test]
async fn a_plain_user_views_only_themselves(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let (admin_token, token) = (token(&app, &admin).await, token(&app, &user).await);
    app.get(format!("/Users/{}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_forbidden();
    app.get(format!("/Users/{}", user.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    app.get(format!("/Users/{}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn startup_pages_after_the_wizard_open_to_administrators_only(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin = token(&app, &User::first_where(User::name.eq("root")).await?.unwrap()).await;
    let viewer = token(&app, &User::factory().create().await?).await;
    app.get("/Startup/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).await.assert_ok();
    app.get("/Startup/User").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).await.assert_ok();
    app.get("/Startup/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", viewer)).await.assert_forbidden();
    app.get("/Startup/User").await.assert_unauthorized();
    app.post("/Startup/User").header("authorization", format!("MediaBrowser Token=\"{}\"", viewer)).json(json!({ "Name": "bob", "Password": "x" })).await.assert_forbidden();
    app.post("/Startup/User").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).json(json!({ "Name": "carol", "Password": "x" })).await.assert_no_content();
    // Jellyfin renames the first account rather than creating one.
    assert_eq!(User::query().count().await?, 2);
    assert!(User::first_where(User::name.eq("carol")).await?.unwrap().is_admin);
    Ok(())
}

#[laravel::test]
async fn a_dashboard_section_returns_the_keys_it_does_not_read(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let sent = json!({ "Theme": "elegantfin", "FutureKey": { "Nested": [1, "two", null] }, "Flag": false });
    app.post("/System/Configuration/futuresection").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(sent.clone()).await.assert_no_content();
    let back = app.get("/System/Configuration/futuresection").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(back, sent);
    Ok(())
}

#[laravel::test]
async fn user_names_ignore_case_and_are_validated(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "Root", password: "password", is_admin: true }).await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d2", Version="1""#;
    app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": "rOOT", "Pw": "password" })).await.assert_ok();
    let t = token(&app, &admin).await;
    let bearer = format!("MediaBrowser Token=\"{t}\"");
    app.post("/Users/New").header("authorization", bearer.as_str()).json(json!({ "Name": "root" })).await.assert_bad_request();
    app.post("/Users/New").header("authorization", bearer.as_str()).json(json!({ "Name": "a/b" })).await.assert_bad_request();
    let bob = app.post("/Users/New").header("authorization", bearer.as_str()).json(json!({ "Name": "bob" })).await.assert_ok().json()["Id"].as_str().unwrap().to_owned();
    app.post(format!("/Users?userId={bob}")).header("authorization", bearer.as_str()).json(json!({ "Name": "ROOT" })).await.assert_bad_request();
    app.post(format!("/Users?userId={bob}")).header("authorization", bearer.as_str()).json(json!({ "Name": "Bob" })).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn a_password_change_signs_out_the_other_devices(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = token(&app, &user).await;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d2", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    let here = format!("MediaBrowser Token=\"{}\"", login.json()["AccessToken"].as_str().unwrap());
    app.post("/Users/Password").header("authorization", here.as_str()).json(json!({ "CurrentPw": "password", "NewPw": "changed" })).await.assert_no_content();
    app.get("/Users/Me").header("authorization", here.as_str()).await.assert_ok();
    app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{other}\"")).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn admin_routes_and_other_users_data_are_refused_to_a_plain_user(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let user = User::factory().create().await?;
    let movie = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let bearer = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/Library/PhysicalPaths").header("authorization", bearer.as_str()).await.assert_forbidden();
    let theirs = format!("/Users/{}/PlayedItems/{}", admin.id.simple(), movie.id.simple());
    app.post(&theirs).header("authorization", bearer.as_str()).await.assert_forbidden();
    app.post(format!("/Users/{}/PlayedItems/{}", user.id.simple(), movie.id.simple())).header("authorization", bearer.as_str()).await.assert_ok();
    let root = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post(&theirs).header("authorization", root.as_str()).await.assert_ok().assert_json_path("Played", true);
    Ok(())
}

#[laravel::test]
async fn a_library_without_collection_type_is_mixed_content(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/Library/VirtualFolders?name=%20Mixte").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.post("/Library/VirtualFolders?name=Mixte").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.get("/Library/VirtualFolders").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok()
        .assert_json_path("0.Name", "Mixte").assert_json_path("0.PrimaryImageItemId", json!(null));
    Ok(())
}
