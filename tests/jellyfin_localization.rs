use app::models::User;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

async fn list(app: &Application, path: &str, token: &str) -> Vec<Value> {
    app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json().as_array().unwrap().clone()
}

fn find<'a>(list: &'a [Value], key: &str, value: &str) -> &'a Value {
    list.iter().find(|v| v[key] == value).unwrap_or_else(|| panic!("no {key} = {value}"))
}

#[laravel::test]
async fn cultures_countries_and_options_are_listed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/Localization/Cultures").await.assert_status(401);
    let token = token(&app, &user).await;

    let cultures = list(&app, "/Localization/Cultures", &token).await;
    let french = find(&cultures, "TwoLetterISOLanguageName", "fr");
    assert_eq!(french["Name"], "French");
    assert_eq!(french["ThreeLetterISOLanguageName"], "fra");
    assert_eq!(french["ThreeLetterISOLanguageNames"], json!(["fra", "fre"]));
    let names: Vec<&str> = cultures.iter().map(|c| c["DisplayName"].as_str().unwrap()).collect();
    assert!(names.windows(2).all(|w| w[0].to_lowercase() <= w[1].to_lowercase()));

    let countries = list(&app, "/Localization/Countries", &token).await;
    let france = find(&countries, "Name", "FR");
    assert_eq!(france["DisplayName"], "France");
    assert_eq!(france["TwoLetterISORegionName"], "FR");
    assert_eq!(france["ThreeLetterISORegionName"], "FRA");

    let options = list(&app, "/Localization/Options", &token).await;
    assert_eq!(find(&options, "Value", "fr")["Name"], "français");
    assert_eq!(find(&options, "Value", "en-US")["Name"], "English");
    // .NET has no native name for these two, so Jellyfin lists the English one.
    assert_eq!(find(&options, "Value", "ab")["Name"], "Abkhazian");
    assert_eq!(find(&options, "Value", "lzh")["Name"], "Literary Chinese");
    Ok(())
}

#[laravel::test]
async fn parental_ratings_follow_the_metadata_country(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let mut user = User::factory().create().await?;
    let token = token(&app, &user).await;

    let us = list(&app, "/Localization/ParentalRatings", &token).await;
    assert_eq!(find(&us, "Name", "PG-13")["Value"], 13);
    assert_eq!(find(&us, "Name", "Unrated").get("Value"), None);
    assert_eq!(us.last().unwrap()["Name"], "Banned");
    assert_eq!(us.first().unwrap()["Name"], "Unrated");

    laravel::model::update!(user { is_admin: true }).await?;
    app.post("/System/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", &token))
        .json(json!({ "MetadataCountryCode": "FR" })).await.assert_no_content();
    let fr = list(&app, "/Localization/ParentalRatings", &token).await;
    let all_public = find(&fr, "Name", "Tous Publics");
    assert_eq!(all_public["Value"], 0);
    assert_eq!(all_public["RatingScore"]["score"], 0);
    assert!(fr.iter().all(|r| r["Name"] != "PG-13"));
    Ok(())
}
