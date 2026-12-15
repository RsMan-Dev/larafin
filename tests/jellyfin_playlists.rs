use app::models::{Item, Library, PlaylistEntry, PlaylistUser, User, UserPolicy};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn a_user_orders_and_edits_a_playlist(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let token = token(&app, &owner).await;

    let body = serde_json::json!({ "Name": "Friday", "Ids": [heat.id.simple().to_string(), thief.id.simple().to_string()] });
    let created = app.post("/playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(body).await;
    let list = created.json()["Id"].as_str().unwrap().to_owned();
    let listed = app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    listed.assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Name", "Heat");
    let second = listed.json()["Items"][1]["PlaylistItemId"].as_str().unwrap().to_owned();

    app.post(format!("/Playlists/{list}/Items/{second}/Move/0")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("Items.0.PlaylistItemId", &second)
        .assert_json_path("Items.1.Name", "Heat");

    app.delete(format!("/Playlists/{list}/Items?entry_ids={second}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Heat");
    Ok(())
}

#[laravel::test]
async fn sharing_gives_read_then_edit_rights(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let reader = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let (owner_token, reader_token, stranger_token) = (token(&app, &owner).await, token(&app, &reader).await, token(&app, &stranger).await);

    let body = serde_json::json!({ "Name": "Friday" });
    let list = app.post("/playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", owner_token)).json(body).await.json()["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Playlists/{list}")).header("authorization", format!("MediaBrowser Token=\"{}\"", stranger_token)).await.assert_status(404);

    app.post(format!("/Playlists/{list}/Users/{}", reader.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", owner_token))
        .json(serde_json::json!({ "CanEdit": false })).await.assert_no_content();
    app.get(format!("/Playlists/{list}")).header("authorization", format!("MediaBrowser Token=\"{}\"", reader_token)).await.assert_successful();
    app.post(format!("/Playlists/{list}/Items?ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", reader_token)).await.assert_forbidden();

    app.get("/Items?IncludeItemTypes=Playlist&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", reader_token)).await.assert_json_path("TotalRecordCount", 1);
    app.get("/Items?IncludeItemTypes=Playlist&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", stranger_token)).await.assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn a_batch_add_then_a_move_keeps_the_order(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let mut ids = Vec::new();
    for name in ["Heat", "Thief", "Alien"] {
        ids.push(create!(Item { kind: "Movie", name: name, sort_name: name }).await?.id.simple().to_string());
    }
    let token = token(&app, &owner).await;

    let list = app.post("/playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(serde_json::json!({ "Name": "Friday" })).await.json()["Id"].as_str().unwrap().to_owned();
    app.post(format!("/Playlists/{list}/Items?ids={}", ids.join(","))).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    let listed = app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    listed.assert_json_path("Items.0.Name", "Heat").assert_json_path("Items.1.Name", "Thief").assert_json_path("Items.2.Name", "Alien");
    let last = listed.json()["Items"][2]["PlaylistItemId"].as_str().unwrap().to_owned();

    app.post(format!("/Playlists/{list}/Items/{last}/Move/0")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("Items.0.PlaylistItemId", &last)
        .assert_json_path("Items.1.Name", "Heat")
        .assert_json_path("Items.2.Name", "Thief");
    Ok(())
}

#[laravel::test]
async fn a_playlist_neither_takes_nor_shows_hidden_items(app: Application) -> laravel::Result<()> {
    let open = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/movies".into()]) }).await?;
    let closed = create!(Library { name: "Adults", kind: "movies", paths: laravel::db::Json(vec!["/media/adults".into()]) }).await?;
    let policy = UserPolicy { enable_all_folders: false, enabled_folders: vec![open.id.simple().to_string()], ..Default::default() };
    let owner = create!(User { name: "kid", password: "password", policy: Some(policy) }).await?;
    let heat = create!(Item { library_id: open.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let secret = create!(Item { library_id: closed.id, kind: "Movie", name: "Secret", sort_name: "Secret" }).await?;
    let bearer = format!("MediaBrowser Token=\"{}\"", token(&app, &owner).await);
    let body = serde_json::json!({ "Name": "Mine", "Ids": [heat.id.simple().to_string(), secret.id.simple().to_string()] });
    let list = app.post("/playlists").header("authorization", bearer.as_str()).json(body).await.json()["Id"].as_str().unwrap().to_owned();
    assert_eq!(PlaylistEntry::query().filter(PlaylistEntry::item_id.eq(secret.id)).count().await?, 0);
    let playlist = laravel::str::Uuid::parse_str(&list).unwrap();
    create!(PlaylistEntry { playlist_id: playlist, item_id: secret.id, position: 1 }).await?;
    app.get(format!("/Playlists/{list}/Items")).header("authorization", bearer.as_str()).await
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Heat");
    Ok(())
}

#[laravel::test]
async fn an_admin_acts_for_a_user_and_a_plain_user_cannot(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let other = User::factory().create().await?;
    let plain = User::factory().create().await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let other_id = other.id.simple().to_string();
    let admin_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let other_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &other).await);
    let plain_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &plain).await);

    let list = app.post("/playlists").header("authorization", admin_auth.as_str()).json(serde_json::json!({ "Name": "Friday", "UserId": other_id })).await.json()["Id"].as_str().unwrap().to_owned();
    let playlist = laravel::str::Uuid::parse_str(&list).unwrap();
    assert!(PlaylistUser::first_where(PlaylistUser::playlist_id.eq(playlist) & PlaylistUser::user_id.eq(other.id)).await?.is_some_and(|row| row.is_owner));

    app.post(format!("/Playlists/{list}/Items?ids={}&userId={other_id}", heat.id.simple())).header("authorization", admin_auth.as_str()).await.assert_no_content();
    let listed = app.get(format!("/Playlists/{list}/Items?userId={other_id}")).header("authorization", admin_auth.as_str()).await;
    listed.assert_json_path("TotalRecordCount", 1);
    let entry = listed.json()["Items"][0]["PlaylistItemId"].as_str().unwrap().to_owned();
    app.delete(format!("/Playlists/{list}/Items?entry_ids={entry}&userId={other_id}")).header("authorization", admin_auth.as_str()).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items?userId={other_id}")).header("authorization", admin_auth.as_str()).await.assert_json_path("TotalRecordCount", 0);

    app.delete(format!("/Items?ids={list}")).header("authorization", other_auth.as_str()).await.assert_no_content();
    app.get(format!("/Playlists/{list}")).header("authorization", other_auth.as_str()).await.assert_status(404);

    let mine = app.post("/playlists").header("authorization", plain_auth.as_str()).json(serde_json::json!({ "Name": "Mine" })).await.json()["Id"].as_str().unwrap().to_owned();
    app.post("/playlists").header("authorization", plain_auth.as_str()).json(serde_json::json!({ "Name": "Theirs", "UserId": other_id })).await.assert_forbidden();
    app.post(format!("/Playlists/{mine}/Items?ids={}&userId={other_id}", heat.id.simple())).header("authorization", plain_auth.as_str()).await.assert_forbidden();
    app.get(format!("/Playlists/{mine}/Items?userId={other_id}")).header("authorization", plain_auth.as_str()).await.assert_forbidden();
    app.delete(format!("/Playlists/{mine}/Items?entry_ids=x&userId={other_id}")).header("authorization", plain_auth.as_str()).await.assert_forbidden();

    app.get(format!("/Playlists/{mine}/Items?userId=00000000000000000000000000000001")).header("authorization", admin_auth.as_str()).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn expanding_a_series_puts_its_episodes_in_its_place(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let film_a = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let film_b = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let show = create!(Item { kind: "Series", name: "Show", sort_name: "Show" }).await?;
    for number in 1..=2 {
        let season = create!(Item { kind: "Season", parent_id: show.id, series_id: show.id, name: format!("Season {number}"), sort_name: format!("Season {number:02}"), index_number: Some(number) }).await?;
        for episode in 1..=2 {
            create!(Item { kind: "Episode", parent_id: season.id, series_id: show.id, name: format!("S{number}E{episode}"), sort_name: format!("S{number}E{episode}"), index_number: Some(episode), parent_index_number: Some(number) }).await?;
        }
    }
    let token = token(&app, &owner).await;
    let ids = [film_a.id, show.id, film_b.id].map(|id| id.simple().to_string());
    let list = app.post("/playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(serde_json::json!({ "Name": "Friday", "Ids": ids })).await.json()["Id"].as_str().unwrap().to_owned();
    let listed = app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    let series_entry = listed.json()["Items"][1]["PlaylistItemId"].as_str().unwrap().to_owned();

    app.post(format!("/Playlists/{list}/Items/{series_entry}/Expand")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 6)
        .assert_json_path("Items.0.Name", "Heat")
        .assert_json_path("Items.1.Name", "S1E1")
        .assert_json_path("Items.2.Name", "S1E2")
        .assert_json_path("Items.3.Name", "S2E1")
        .assert_json_path("Items.4.Name", "S2E2")
        .assert_json_path("Items.5.Name", "Thief");
    Ok(())
}

#[laravel::test]
async fn adding_a_folder_with_expand_folders_adds_its_tracks(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let album = create!(Item { kind: "MusicAlbum", name: "Album", sort_name: "Album" }).await?;
    create!(Item { kind: "Audio", parent_id: album.id, name: "Two", sort_name: "Two", index_number: Some(2) }).await?;
    create!(Item { kind: "Audio", parent_id: album.id, name: "One", sort_name: "One", index_number: Some(1) }).await?;
    let token = token(&app, &owner).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);

    let plain = app.post("/playlists").header("authorization", auth.clone()).json(serde_json::json!({ "Name": "Plain" })).await.json()["Id"].as_str().unwrap().to_owned();
    app.post(format!("/Playlists/{plain}/Items?ids={}", album.id.simple())).header("authorization", auth.clone()).await.assert_no_content();
    app.get(format!("/Playlists/{plain}/Items")).header("authorization", auth.clone()).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Album");

    let expanded = app.post("/playlists").header("authorization", auth.clone()).json(serde_json::json!({ "Name": "Expanded" })).await.json()["Id"].as_str().unwrap().to_owned();
    app.post(format!("/Playlists/{expanded}/Items?ids={}&expandFolders=true", album.id.simple())).header("authorization", auth.clone()).await.assert_no_content();
    app.get(format!("/Playlists/{expanded}/Items")).header("authorization", auth).await
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.Name", "One")
        .assert_json_path("Items.1.Name", "Two");
    Ok(())
}

#[laravel::test]
async fn expanding_an_episode_changes_nothing(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let episode = create!(Item { kind: "Episode", name: "Pilot", sort_name: "Pilot", index_number: Some(1), parent_index_number: Some(1) }).await?;
    let film = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let token = token(&app, &owner).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    let ids = [episode.id, film.id].map(|id| id.simple().to_string());
    let list = app.post("/playlists").header("authorization", auth.clone()).json(serde_json::json!({ "Name": "Friday", "Ids": ids })).await.json()["Id"].as_str().unwrap().to_owned();
    let listed = app.get(format!("/Playlists/{list}/Items")).header("authorization", auth.clone()).await;
    let first = listed.json()["Items"][0]["PlaylistItemId"].as_str().unwrap().to_owned();

    app.post(format!("/Playlists/{list}/Items/{first}/Expand")).header("authorization", auth.clone()).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Items")).header("authorization", auth).await
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.PlaylistItemId", &first)
        .assert_json_path("Items.1.Name", "Heat");
    Ok(())
}

#[laravel::test]
async fn editors_manage_shares_but_only_the_owner_lists_them(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let editor = User::factory().create().await?;
    let reader = User::factory().create().await?;
    let (owner_token, editor_token) = (token(&app, &owner).await, token(&app, &editor).await);
    let auth = |t: &str| format!("MediaBrowser Token=\"{}\"", t);

    let list = app.post("/playlists").header("authorization", auth(&owner_token)).json(serde_json::json!({ "Name": "Friday" })).await.json()["Id"].as_str().unwrap().to_owned();
    app.post(format!("/Playlists/{list}/Users/{}", editor.id.simple())).header("authorization", auth(&owner_token)).json(serde_json::json!({ "CanEdit": true })).await.assert_no_content();
    app.post(format!("/Playlists/{list}/Users/{}", reader.id.simple())).header("authorization", auth(&owner_token)).json(serde_json::json!({ "CanEdit": false })).await.assert_no_content();
    app.get(format!("/Playlists/{list}/Users")).header("authorization", auth(&editor_token)).await.assert_forbidden();
    let rows = app.get(format!("/Playlists/{list}/Users")).header("authorization", auth(&owner_token)).await.json();
    assert_eq!(rows.as_array().unwrap().len(), 2);

    app.post(format!("/playlists/{list}")).header("authorization", auth(&editor_token)).json(serde_json::json!({ "Users": [] })).await.assert_no_content();
    let rows = app.get(format!("/Playlists/{list}/Users")).header("authorization", auth(&owner_token)).await.json();
    assert!(rows.as_array().unwrap().is_empty());
    Ok(())
}
