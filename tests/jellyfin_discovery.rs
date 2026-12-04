use app::jellyfin::discovery::{DiscoveryInfo, reply};
use app::models::User;
use laravel::testing::prelude::*;

fn info() -> DiscoveryInfo {
    DiscoveryInfo { address: "http://192.168.1.10:8096".into(), id: "abc".into(), name: "Salon".into(), endpoint_address: None }
}

#[test]
fn the_question_gets_the_discovery_info_with_jellyfins_keys() {
    let answer = reply(b"who is JellyfinServer?", &info()).expect("answer");
    let json: serde_json::Value = serde_json::from_slice(&answer).unwrap();
    assert_eq!(json["Address"], "http://192.168.1.10:8096");
    assert_eq!(json["Id"], "abc");
    assert_eq!(json["Name"], "Salon");
    assert!(json["EndpointAddress"].is_null());
    assert_eq!(json.as_object().unwrap().len(), 4);
}

#[test]
fn other_messages_get_no_answer() {
    assert!(reply(b"hello", &info()).is_none());
    assert!(reply(b"", &info()).is_none());
}

#[laravel::test]
async fn the_manifest_names_a_start_url(app: Application) -> laravel::Result<()> {
    let manifest = app.get("/web/manifest.json").await.assert_ok().json();
    assert_eq!(manifest["name"], "Jellyfin");
    assert!(manifest["display"].is_string());
    assert!(manifest["start_url"].is_string());
    Ok(())
}

#[laravel::test]
async fn the_start_url_opens_the_home_page(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let start = app.get("/web/manifest.json").await.assert_ok().json()["start_url"].as_str().unwrap().to_owned();
    app.get(format!("/web/{start}")).acting_as(&user).await.assert_ok();
    Ok(())
}
