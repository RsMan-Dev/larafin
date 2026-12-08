use app::models::{Item, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// The system configuration is read from disk, so the test sets its own folder up.
fn fake_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-season-specials-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("jellyfin/configuration")).unwrap();
    // `saved` reads the process environment, which `with_envs` does not set.
    unsafe { std::env::set_var("LOCAL_DISK_ROOT", &dir) };
    app::testing::configure().with_envs([("LOCAL_DISK_ROOT", dir.to_str().unwrap())]).create()
}

fn set_display_specials(on: bool) {
    let file = std::env::temp_dir().join("larafin-season-specials-test/jellyfin/configuration/system.json");
    std::fs::write(file, json!({ "DisplaySpecialsWithinSeasons": on }).to_string()).unwrap();
}

#[laravel::test(app = fake_app)]
async fn season_lists_specials_that_air_within_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();

    let series = create!(Item { kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    let special = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Specials", sort_name: "Specials", index_number: 0 }).await?;
    let season = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    for (n, name) in [(1, "1x1"), (2, "1x2"), (3, "1x3")] {
        create!(Item { parent_id: season.id, series_id: series.id, kind: "Episode", name: name, sort_name: name, index_number: n, parent_index_number: 1 }).await?;
    }
    create!(Item { parent_id: special.id, series_id: series.id, kind: "Episode", name: "0x1", sort_name: "0x1", index_number: 1, parent_index_number: 0,
        airs_before_season: 1, airs_before_episode: 2 }).await?;
    create!(Item { parent_id: special.id, series_id: series.id, kind: "Episode", name: "0x2", sort_name: "0x2", index_number: 2, parent_index_number: 0,
        airs_after_season: 1 }).await?;
    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    let url = format!("/Shows/{}/Episodes?seasonId={}", series.id.simple(), season.id.simple());
    let auth_value = format!("MediaBrowser Token=\"{}\"", token);

    set_display_specials(true);
    app.get(&url).header("authorization", &auth_value).await.assert_ok()
        .assert_json_path("Items.0.Name", "1x1")
        .assert_json_path("Items.1.Name", "0x1")
        .assert_json_path("Items.2.Name", "1x2")
        .assert_json_path("Items.3.Name", "1x3")
        .assert_json_path("Items.4.Name", "0x2");

    set_display_specials(false);
    app.get(&url).header("authorization", &auth_value).await.assert_ok()
        .assert_json_path("Items.0.Name", "1x1")
        .assert_json_path("Items.1.Name", "1x2")
        .assert_json_path("Items.2.Name", "1x3");
    Ok(())
}
