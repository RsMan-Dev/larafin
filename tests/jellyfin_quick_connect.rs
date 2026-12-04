use app::models::User;
use laravel::testing::prelude::*;
use serde_json::json;

const AUTH: &str = r#"MediaBrowser Client="Tv", Device="Salon", DeviceId="tv1", Version="1""#;

#[laravel::test]
async fn a_code_approved_by_a_user_signs_the_new_client_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let login = app.post("/Users/AuthenticateByName").header("authorization", AUTH).json(json!({ "Username": user.name, "Pw": "password" })).await.json();
    let token = login["AccessToken"].as_str().unwrap().to_owned();

    app.get("/QuickConnect/Enabled").await.assert_ok();
    let started = app.post("/QuickConnect/Initiate").header("authorization", AUTH).await.assert_ok().json();
    let (secret, code) = (started["Secret"].as_str().unwrap().to_owned(), started["Code"].as_str().unwrap().to_owned());
    app.post("/Users/AuthenticateWithQuickConnect").json(json!({ "Secret": secret })).await.assert_unauthorized();
    app.post(format!("/QuickConnect/Authorize?code={code}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    app.get(format!("/QuickConnect/Connect?secret={secret}")).await.assert_ok().assert_json_path("Authenticated", true);
    let signed = app.post("/Users/AuthenticateWithQuickConnect").header("authorization", AUTH).json(json!({ "Secret": secret })).await.assert_ok().json();
    assert_eq!(signed["User"]["Name"], user.name.as_str());
    app.post("/Users/AuthenticateWithQuickConnect").json(json!({ "Secret": secret })).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn a_forgotten_password_becomes_the_pin(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/Users/ForgotPassword").json(json!({ "EnteredUsername": "nobody" })).await.assert_ok().assert_json_path("Action", "ContactAdmin");
    let started = app.post("/Users/ForgotPassword").json(json!({ "EnteredUsername": user.name })).await.assert_ok().json();
    assert_eq!(started["Action"], "PinCode");
    let file = started["PinFile"].as_str().unwrap().trim_end_matches(" (local disk)").to_owned();
    let pin: serde_json::Value = serde_json::from_slice(&laravel::storage::disk("local")?.get(&file).await?)?;
    let pin = pin["Pin"].as_str().unwrap().to_owned();
    app.post("/Users/ForgotPassword/Pin").json(json!({ "Pin": "wrong" })).await.assert_ok().assert_json_path("Success", false);
    app.post("/Users/ForgotPassword/Pin").json(json!({ "Pin": pin })).await.assert_ok().assert_json_path("UsersReset.0", user.name.as_str());
    app.post("/Users/AuthenticateByName").header("authorization", AUTH).json(json!({ "Username": user.name, "Pw": pin })).await.assert_ok();
    Ok(())
}
