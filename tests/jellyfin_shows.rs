use app::models::{Item, User, UserItem};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

#[laravel::test]
async fn shows_list_seasons_episodes_and_next_up(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();

    let series = create!(Item {
        kind: "Series",
        name: "Severance",
        sort_name: "Severance",
        original_language: "en",
    })
    .await?;
    let special_season = create!(Item {
        parent_id: series.id,
        series_id: series.id,
        kind: "Season",
        name: "Specials",
        sort_name: "Specials",
        index_number: 0,
    })
    .await?;
    let season = create!(Item {
        parent_id: series.id,
        series_id: series.id,
        kind: "Season",
        name: "Season 1",
        sort_name: "Season 1",
        index_number: 1,
    })
    .await?;
    create!(Item {
        parent_id: special_season.id,
        series_id: series.id,
        kind: "Episode",
        name: "Special",
        sort_name: "Special",
        index_number: 1,
        parent_index_number: 0,
    })
    .await?;
    let mut first = None;
    for number in 1..=3 {
        let episode = create!(Item {
            parent_id: season.id,
            series_id: series.id,
            kind: "Episode",
            name: format!("Episode {number}"),
            sort_name: format!("Episode {number}"),
            index_number: number,
            parent_index_number: 1,
        })
        .await?;
        first.get_or_insert(episode.id);
    }
    create!(UserItem {
        user_id: user.id,
        item_id: first.unwrap(),
        played: true,
        last_played_at: laravel::now(),
    })
    .await?;

    let show = series.id.simple().to_string();
    app.get(&format!("/shows/{show}/seasons?Fields=RecursiveItemCount")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.IndexNumber", 0)
        .assert_json_path("Items.1.IndexNumber", 1)
        .assert_json_path("Items.1.RecursiveItemCount", 3)
        .assert_json_path("Items.1.UserData.UnplayedItemCount", 2)
        .assert_json_path("Items.1.OriginalLanguage", "en");
    app.get(&format!("/shows/{show}/episodes?season_id={}", season.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 3)
        .assert_json_path("Items.0.OriginalLanguage", "en");
    app.get("/shows/next_up?limit=0").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_count_at("Items", 0);
    app.get("/shows/next_up").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("Items.0.IndexNumber", 2)
        .assert_json_path("Items.0.SeriesName", "Severance");
    Ok(())
}

#[laravel::test]
async fn next_up_resumes_an_episode_started_but_not_finished(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();

    let series = create!(Item { kind: "Series", name: "La Voie du tablier", sort_name: "La Voie du tablier" }).await?;
    let season = create!(Item {
        parent_id: series.id,
        series_id: series.id,
        kind: "Season",
        name: "Season 1",
        sort_name: "Season 1",
        index_number: 1,
    })
    .await?;
    let episode = create!(Item {
        parent_id: season.id,
        series_id: series.id,
        kind: "Episode",
        name: "Episode 1",
        sort_name: "Episode 1",
        index_number: 1,
        parent_index_number: 1,
    })
    .await?;
    create!(UserItem {
        user_id: user.id,
        item_id: episode.id,
        played: false,
        position_seconds: 600,
        last_played_at: laravel::now(),
    })
    .await?;

    app.get("/shows/next_up").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Episode 1")
        .assert_json_path("Items.0.SeriesName", "La Voie du tablier");
    Ok(())
}

#[laravel::test]
async fn next_up_picks_the_begun_episode_when_numbers_are_missing(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();

    let series = create!(Item { kind: "Series", name: "Cyberpunk: Edgerunners", sort_name: "Cyberpunk: Edgerunners" }).await?;
    let season = create!(Item {
        parent_id: series.id,
        series_id: series.id,
        kind: "Season",
        name: "Season 1",
        sort_name: "Season 1",
        index_number: 1,
    })
    .await?;
    let mut episodes = Vec::new();
    for number in 1..=3 {
        episodes.push(create!(Item {
            parent_id: season.id,
            series_id: series.id,
            kind: "Episode",
            name: format!("Episode {number}"),
            sort_name: format!("Episode {number:02}"),
        })
        .await?);
    }
    let begun = create!(Item {
        parent_id: season.id,
        series_id: series.id,
        kind: "Episode",
        name: "Episode 8",
        sort_name: "Episode 08",
    })
    .await?;
    for episode in &episodes[..2] {
        create!(UserItem { user_id: user.id, item_id: episode.id, played: true, last_played_at: laravel::now() }).await?;
    }
    create!(UserItem { user_id: user.id, item_id: begun.id, played: false, play_count: 1, last_played_at: laravel::now() }).await?;

    app.get("/shows/next_up").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("Items.0.Name", "Episode 8")
        .assert_json_path("Items.0.SeriesName", "Cyberpunk: Edgerunners");
    Ok(())
}

#[laravel::test]
async fn an_admin_sets_a_series_status_by_hand(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true }).await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": admin.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();
    let series = create!(Item { kind: "Series", name: "Severance", sort_name: "Severance" }).await?;

    app.post(format!("/items/{}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token))
        .json(json!({ "Name": "Severance", "Status": "Ended" })).await.assert_no_content();
    app.get(format!("/items/{}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("Status", "Ended");
    Ok(())
}

#[laravel::test]
async fn episodes_follow_their_numbers_and_an_unnumbered_one_comes_last(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();

    let series = create!(Item { kind: "Series", name: "Dark", sort_name: "Dark" }).await?;
    let season1 = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    let season2 = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 2", sort_name: "Season 2", index_number: 2 }).await?;
    create!(Item { parent_id: season2.id, series_id: series.id, kind: "Episode", name: "S2E1", sort_name: "S2E1", index_number: 1, parent_index_number: 2 }).await?;
    create!(Item { parent_id: season1.id, series_id: series.id, kind: "Episode", name: "S1E2", sort_name: "S1E2", index_number: 2, parent_index_number: 1 }).await?;
    create!(Item { parent_id: season1.id, series_id: series.id, kind: "Episode", name: "S1E1", sort_name: "S1E1", index_number: 1, parent_index_number: 1 }).await?;
    // Seen on Jellyfin: an unnumbered episode linked to season 1 is listed again in the unnumbered season, which comes last.
    create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season Unknown", sort_name: "season unknown" }).await?;
    create!(Item { parent_id: season1.id, series_id: series.id, kind: "Episode", name: "Bonus", sort_name: "Bonus" }).await?;

    app.get(format!("/Shows/{}/Episodes", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "S1E1")
        .assert_json_path("Items.1.Name", "S1E2")
        .assert_json_path("Items.2.Name", "S2E1")
        .assert_json_path("Items.3.Name", "Bonus");
    Ok(())
}

#[laravel::test]
async fn next_up_without_a_limit_lists_every_show(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();

    for n in 0..25 {
        let title = format!("Show {n:02}");
        let series = create!(Item { kind: "Series", name: &title, sort_name: &title }).await?;
        let season = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
        let first = create!(Item { parent_id: season.id, series_id: series.id, kind: "Episode", name: "Episode 1", sort_name: "Episode 1", index_number: 1, parent_index_number: 1 }).await?;
        create!(Item { parent_id: season.id, series_id: series.id, kind: "Episode", name: "Episode 2", sort_name: "Episode 2", index_number: 2, parent_index_number: 1 }).await?;
        create!(UserItem { user_id: user.id, item_id: first.id, played: false, position_seconds: 600, last_played_at: laravel::now() }).await?;
    }

    app.get("/Shows/NextUp").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_count_at("Items", 25)
        .assert_json_path("TotalRecordCount", 25);
    app.get("/Shows/NextUp?Limit=5").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_count_at("Items", 5);
    Ok(())
}
