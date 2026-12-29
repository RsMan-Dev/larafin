//! Jellyfin's per-user guards: disabled accounts, lockout, remote access, schedules, sessions, devices, playback.

use larafin_db::{AccessSchedule, Item, Library, User, UserPolicy};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

fn auth(device: &str) -> String {
    format!(r#"MediaBrowser Client="Test", Device="Box", DeviceId="{device}", Version="1""#)
}

async fn sign_in(app: &Application, name: &str, pw: &str, device: &str) -> laravel::testing::TestResponse {
    app.post("/Users/AuthenticateByName").header("authorization", auth(device)).json(json!({ "Username": name, "Pw": pw })).await
}

async fn with_policy(user: &mut User, policy: UserPolicy) -> laravel::Result<()> {
    update!(user { policy: Some(policy) }).await
}

#[laravel::test]
async fn a_disabled_account_loses_its_tokens_and_web_session(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let token = sign_in(&app, &user.name, "password", "d1").await.assert_ok().json()["AccessToken"].as_str().unwrap().to_owned();
    let bearer = format!("MediaBrowser Token=\"{token}\"");
    app.get("/Users/Me").header("authorization", bearer.as_str()).await.assert_ok();
    app.get("/web").acting_as(&user).await.assert_ok();
    update!(user { is_disabled: true }).await?;
    app.get("/Users/Me").header("authorization", bearer.as_str()).await.assert_unauthorized();
    app.get("/web").acting_as(&user).await.assert_redirect_to("/web/login");
    sign_in(&app, &user.name, "password", "d1").await.assert_unauthorized();
    app.post("/web/login").form([("name", user.name.as_str()), ("password", "password")]).await.assert_guest();
    Ok(())
}

#[laravel::test]
async fn wrong_passwords_lock_the_account_out(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    with_policy(&mut user, UserPolicy { login_attempts_before_lockout: 3, ..Default::default() }).await?;
    sign_in(&app, &user.name, "wrong", "d1").await.assert_unauthorized();
    sign_in(&app, &user.name, "wrong", "d1").await.assert_unauthorized();
    // A success in between starts the count again.
    sign_in(&app, &user.name, "password", "d1").await.assert_ok();
    let fresh = User::find(user.id).await?;
    assert_eq!(fresh.unwrap().policy.unwrap_or_default().invalid_login_attempt_count, 0);
    for _ in 0..3 {
        sign_in(&app, &user.name, "wrong", "d1").await.assert_unauthorized();
    }
    assert!(User::find(user.id).await?.unwrap().is_disabled, "three failures disable the account");
    sign_in(&app, &user.name, "password", "d1").await.assert_unauthorized();

    // -1 never locks out.
    let mut other = User::factory().create().await?;
    with_policy(&mut other, UserPolicy { login_attempts_before_lockout: -1, ..Default::default() }).await?;
    // Another address: the sign-in throttle allows ten a minute from each.
    let other_in = |pw: &str| app.post("/Users/AuthenticateByName").with_ip([198, 51, 100, 2]).header("authorization", auth("d1")).json(json!({ "Username": other.name, "Pw": pw }));
    for _ in 0..5 {
        other_in("wrong").await.assert_unauthorized();
    }
    other_in("password").await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn remote_access_and_schedules_are_enforced(app: Application) -> laravel::Result<()> {
    // The settings live on the local disk, which parallel tests share unless faked.
    let _local = laravel::storage::fake("local")?;
    // The test disk is shared: no local network left over from another test.
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({})).await?;
    let mut user = User::factory().create().await?;
    with_policy(&mut user, UserPolicy { enable_remote_access: false, ..Default::default() }).await?;
    let remote = |pw: &str| app.post("/Users/AuthenticateByName").with_ip([203, 0, 113, 7]).header("authorization", auth("d1")).json(json!({ "Username": user.name, "Pw": pw }));
    remote("password").await.assert_unauthorized();
    let token = sign_in(&app, &user.name, "password", "d1").await.assert_ok().json()["AccessToken"].as_str().unwrap().to_owned();
    app.get("/Users/Me").with_ip([203, 0, 113, 7]).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_unauthorized();

    let never = vec![AccessSchedule { day_of_week: "Everyday".into(), start_hour: 25.0, end_hour: 26.0, ..Default::default() }];
    let always = vec![AccessSchedule { day_of_week: "Everyday".into(), start_hour: 0.0, end_hour: 24.0, ..Default::default() }];
    let mut kid = User::factory().create().await?;
    with_policy(&mut kid, UserPolicy { access_schedules: always, ..Default::default() }).await?;
    let token = sign_in(&app, &kid.name, "password", "d1").await.assert_ok().json()["AccessToken"].as_str().unwrap().to_owned();
    with_policy(&mut kid, UserPolicy { access_schedules: never.clone(), ..Default::default() }).await?;
    app.get("/Users/Me").header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_unauthorized();
    sign_in(&app, &kid.name, "password", "d1").await.assert_unauthorized();

    // Administrators are not held to a schedule.
    let mut admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    with_policy(&mut admin, UserPolicy { is_administrator: true, access_schedules: never, ..Default::default() }).await?;
    sign_in(&app, "root", "password", "d1").await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn sessions_and_devices_are_limited(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    with_policy(&mut user, UserPolicy { max_active_sessions: 1, ..Default::default() }).await?;
    sign_in(&app, &user.name, "password", "d1").await.assert_ok();
    sign_in(&app, &user.name, "password", "d2").await.assert_forbidden();
    // The same device signs in again in place of its own session.
    sign_in(&app, &user.name, "password", "d1").await.assert_ok();

    let mut other = User::factory().create().await?;
    with_policy(&mut other, UserPolicy { enable_all_devices: false, enabled_devices: vec!["d1".into()], ..Default::default() }).await?;
    sign_in(&app, &other.name, "password", "d2").await.assert_forbidden();
    sign_in(&app, &other.name, "password", "d1").await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_user_without_playback_gets_no_sources(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec![]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", runtime_seconds: 6000 }).await?;
    movie.save_media(larafin_db::Stored::default()).await?;
    let token = sign_in(&app, &user.name, "password", "d1").await.json()["AccessToken"].as_str().unwrap().to_owned();
    let url = format!("/Items/{}/PlaybackInfo?UserId={}", movie.id.simple(), user.id.simple());
    let bearer = format!("MediaBrowser Token=\"{token}\"");
    let info = app.get(url.as_str()).header("authorization", bearer.as_str()).await.assert_ok().json();
    assert!(info["ErrorCode"].is_null() && !info["MediaSources"].as_array().unwrap().is_empty(), "{info}");
    with_policy(&mut user, UserPolicy { enable_media_playback: false, ..Default::default() }).await?;
    app.get(url.as_str()).header("authorization", bearer.as_str()).await.assert_ok().assert_json_path("ErrorCode", "NotAllowed").assert_json_path("MediaSources", json!([]));
    // Streams open without a token, as in Jellyfin; with one, its user's permission holds.
    let stream = format!("/Videos/{}/stream?static=true", movie.id.simple());
    app.get(stream.as_str()).header("authorization", bearer.as_str()).await.assert_forbidden();
    app.get(format!("/Audio/{}/stream", movie.id.simple())).header("authorization", bearer.as_str()).await.assert_forbidden();
    assert_ne!(app.get(stream.as_str()).await.status(), 403);
    Ok(())
}

#[laravel::test]
async fn preference_access_guards_the_users_own_settings(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let token = sign_in(&app, &user.name, "password", "d1").await.json()["AccessToken"].as_str().unwrap().to_owned();
    let bearer = format!("MediaBrowser Token=\"{token}\"");
    with_policy(&mut user, UserPolicy { enable_user_preference_access: false, ..Default::default() }).await?;
    let post = |url: &str, body: serde_json::Value| app.post(url).header("authorization", bearer.as_str()).json(body);
    post("/Users/Password", json!({ "CurrentPw": "password", "NewPw": "other" })).await.assert_forbidden();
    post("/Users", json!({ "Name": "renamed" })).await.assert_forbidden();
    post("/Users/Configuration", json!({})).await.assert_forbidden();
    app.delete("/UserImage").header("authorization", bearer.as_str()).await.assert_forbidden();
    app.get("/Users/Me").header("authorization", bearer.as_str()).await.assert_ok();
    with_policy(&mut user, UserPolicy::default()).await?;
    post("/Users/Configuration", json!({})).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn a_user_without_transcoding_gets_direct_play_only(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec![]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", runtime_seconds: 6000 }).await?;
    movie.save_media(larafin_db::Stored::default()).await?;
    let token = sign_in(&app, &user.name, "password", "d1").await.json()["AccessToken"].as_str().unwrap().to_owned();
    // A profile that plays nothing directly: the server must transcode.
    let body = json!({ "DeviceProfile": { "DirectPlayProfiles": [], "TranscodingProfiles": [{ "Type": "Video", "Container": "ts", "Protocol": "hls", "VideoCodec": "h264", "AudioCodec": "aac", "Context": "Streaming" }] } });
    let url = format!("/Items/{}/PlaybackInfo?UserId={}", movie.id.simple(), user.id.simple());
    let info = || app.post(url.as_str()).header("authorization", format!("MediaBrowser Token=\"{token}\"")).json(body.clone());
    let source = info().await.assert_ok().json()["MediaSources"][0].clone();
    assert!(source["SupportsTranscoding"] == true && source["TranscodingUrl"].is_string(), "{source}");
    let off = UserPolicy { enable_audio_playback_transcoding: false, enable_video_playback_transcoding: false, enable_playback_remuxing: false, ..Default::default() };
    with_policy(&mut user, off).await?;
    let source = info().await.assert_ok().json()["MediaSources"][0].clone();
    assert!(source["SupportsTranscoding"] == false && source["TranscodingUrl"].is_null(), "{source}");
    Ok(())
}

#[laravel::test]
async fn the_login_screen_lists_visible_users_only(app: Application) -> laravel::Result<()> {
    // The settings live on the local disk, which parallel tests share unless faked.
    let _local = laravel::storage::fake("local")?;
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({})).await?;
    let mut shown = User::factory().create().await?;
    with_policy(&mut shown, UserPolicy { is_hidden: false, ..Default::default() }).await?;
    User::factory().create().await?;
    let mut local_only = User::factory().create().await?;
    with_policy(&mut local_only, UserPolicy { is_hidden: false, enable_remote_access: false, ..Default::default() }).await?;
    let mut one_device = User::factory().create().await?;
    with_policy(&mut one_device, UserPolicy { is_hidden: false, enable_all_devices: false, enabled_devices: vec!["d1".into()], ..Default::default() }).await?;
    let names = |r: laravel::testing::TestResponse| { let mut n: Vec<String> = r.assert_ok().json().as_array().unwrap().iter().map(|u| u["Name"].as_str().unwrap().to_owned()).collect(); n.sort(); n };
    let mut all = vec![shown.name.clone(), local_only.name.clone(), one_device.name.clone()];
    all.sort();
    assert_eq!(names(app.get("/Users/Public").header("authorization", auth("d1")).await), all);
    let mut d2 = vec![shown.name.clone(), local_only.name.clone()];
    d2.sort();
    assert_eq!(names(app.get("/Users/Public").header("authorization", auth("d2")).await), d2);
    assert_eq!(names(app.get("/Users/Public").with_ip([203, 0, 113, 7]).header("authorization", auth("d2")).await), vec![shown.name.clone()]);
    Ok(())
}
