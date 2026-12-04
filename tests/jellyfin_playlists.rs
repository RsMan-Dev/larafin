use app::models::{Item, User};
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
