use laravel::testing::prelude::*;

#[laravel::test]
async fn any_casing_reaches_the_snake_case_route(app: Application) {
    app.get("/System/Info/Public").await.assert_ok().assert_json_path("ProductName", "Jellyfin Server");
    app.get("/system/info/public").await.assert_ok();
}

#[laravel::test]
async fn a_device_token_authenticates_later_requests(app: Application) -> laravel::Result<()> {
    let user = app::models::User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.assert_ok().assert_json_path("User.Policy.IsAdministrator", false).assert_json_path("User.Id", user.id.simple().to_string().as_str());
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();
    app.get("/Users/Me").header("x-emby-token", &token).await.assert_ok().assert_json_path("Name", user.name.as_str());
    app.get("/Users/Me").await.assert_unauthorized();
    app.post("/Users/AuthenticateByName").json(serde_json::json!({ "Username": user.name, "Pw": "nope" })).await.assert_unauthorized();
    Ok(())
}
