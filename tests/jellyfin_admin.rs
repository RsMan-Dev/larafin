use app::models::User;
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
    let bob = app.post("/Users/New").header("x-emby-token", &token).json(json!({ "Name": "bob", "Password": "secret" })).await;
    let id = bob.assert_ok().json()["Id"].as_str().unwrap().to_owned();
    app.get("/Users").header("x-emby-token", &token).await.assert_ok().assert_json_path("1.Name", "root");
    app.post(format!("/Users/{id}/Policy")).header("x-emby-token", &token)
        .json(json!({ "IsAdministrator": true, "IsDisabled": false, "EnableContentDeletion": true })).await.assert_no_content();
    app.post(format!("/Users?userId={id}")).header("x-emby-token", &token).json(json!({ "Name": "robert" })).await.assert_no_content();
    app.post(format!("/Users/Configuration?userId={id}")).header("x-emby-token", &token).json(json!({ "SubtitleMode": "Always" })).await.assert_no_content();
    app.get(format!("/Users/{id}")).header("x-emby-token", &token).await.assert_ok().assert_json_path("Name", "robert")
        .assert_json_path("Policy.IsAdministrator", true).assert_json_path("Policy.EnableContentDeletion", true)
        .assert_json_path("Configuration.SubtitleMode", "Always");
    let own = admin.id.simple().to_string();
    app.post(format!("/Users/{own}/Policy")).header("x-emby-token", &token).json(json!({ "IsAdministrator": false })).await.assert_forbidden();
    app.delete(format!("/Users/{own}")).header("x-emby-token", &token).await.assert_forbidden();
    app.delete(format!("/Users/{id}")).header("x-emby-token", &token).await.assert_no_content();
    assert!(User::first_where(User::name.eq("robert")).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn a_plain_user_sees_only_themselves_and_cannot_create(app: Application) -> laravel::Result<()> {
    create!(User { name: "root", password: "password", is_admin: true }).await?;
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.get("/Users").header("x-emby-token", &token).await.assert_ok().assert_json_count(1);
    app.post("/Users/New").header("x-emby-token", &token).json(json!({ "Name": "eve" })).await.assert_forbidden();
    Ok(())
}
