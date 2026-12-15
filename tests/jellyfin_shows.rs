use app::models::{Item, SeriesProgress, User, UserItem};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Dates, ToSpan};
use laravel::time::Timestamp;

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
    SeriesProgress::rebuild().await?;

    let show = series.id.simple().to_string();
    app.get(format!("/shows/{show}/seasons?Fields=RecursiveItemCount")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.IndexNumber", 0)
        .assert_json_path("Items.1.IndexNumber", 1)
        .assert_json_path("Items.1.RecursiveItemCount", 3)
        .assert_json_path("Items.1.UserData.UnplayedItemCount", 2)
        .assert_json_path("Items.1.OriginalLanguage", "en");
    app.get(format!("/shows/{show}/episodes?season_id={}", season.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 3)
        .assert_json_path("Items.0.OriginalLanguage", "en");
    app.get("/shows/next_up?limit=0").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_count_at("Items", 1);
    app.get("/shows/next_up").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("Items.0.IndexNumber", 2)
        .assert_json_path("Items.0.SeriesName", "Severance");
    Ok(())
}

#[laravel::test]
async fn a_started_episode_is_resumed_not_next_up(app: Application) -> laravel::Result<()> {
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
        position_ms: 600_000,
        last_played_at: laravel::now(),
    })
    .await?;
    SeriesProgress::rebuild().await?;

    app.get("/shows/next_up").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    app.get("/user_items/resume").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_ok()
        .assert_json_path("Items.0.Name", "Episode 1")
        .assert_json_path("Items.0.SeriesName", "La Voie du tablier");
    Ok(())
}

#[laravel::test]
async fn resume_picks_the_begun_episode_when_numbers_are_missing(app: Application) -> laravel::Result<()> {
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
    SeriesProgress::rebuild().await?;

    app.get("/user_items/resume").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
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

    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    app.get(format!("/Shows/{}/Episodes", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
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
        create!(UserItem { user_id: user.id, item_id: first.id, played: true, last_played_at: laravel::now() }).await?;
    }
    SeriesProgress::rebuild().await?;

    app.get("/Shows/NextUp").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_count_at("Items", 25)
        .assert_json_path("TotalRecordCount", 25);
    app.get("/Shows/NextUp?Limit=5").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_count_at("Items", 5);
    Ok(())
}

/// A show with one season of `count` numbered episodes.
async fn show(name: &str, count: i32) -> laravel::Result<(Item, Vec<Item>)> {
    let series = create!(Item { kind: "Series", name: name, sort_name: name }).await?;
    let season = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    let mut episodes = Vec::new();
    for number in 1..=count {
        episodes.push(create!(Item { parent_id: season.id, series_id: series.id, kind: "Episode", name: format!("Episode {number}"), sort_name: format!("Episode {number:02}"), index_number: number, parent_index_number: 1 }).await?);
    }
    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    Ok((series, episodes))
}

/// A moment `seconds` away from now.
fn at(seconds: i64) -> laravel::Result<Timestamp> {
    Ok(Timestamp::from_second(laravel::now().timestamp().as_second() + seconds)?)
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn auth(token: &str) -> String {
    format!("MediaBrowser Token=\"{token}\"")
}

#[laravel::test]
async fn a_show_started_many_times_is_one_resume_card(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (_, episodes) = show("Severance", 8).await?;
    for (n, episode) in episodes.iter().enumerate() {
        create!(UserItem { user_id: user.id, item_id: episode.id, position_ms: 120_000, last_played_at: at(n as i64)? }).await?;
    }
    SeriesProgress::rebuild().await?;

    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.Name", "Episode 8");
    app.get("/shows/next_up").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn the_episode_after_a_finished_one_is_resumed_and_next_up(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (_, episodes) = show("Severance", 3).await?;
    app.post(format!("/UserPlayedItems/{}", episodes[0].id.simple())).header("authorization", auth(&token)).await.assert_ok();

    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Episode 2");
    app.get("/shows/next_up").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Episode 2");
    Ok(())
}

#[laravel::test]
async fn a_show_finished_leaves_resume_and_next_up(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (_, episodes) = show("Severance", 2).await?;
    for episode in &episodes {
        app.post(format!("/UserPlayedItems/{}", episode.id.simple())).header("authorization", auth(&token)).await.assert_ok();
    }

    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    app.get("/shows/next_up").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn rewatching_an_earlier_episode_moves_resume_back_to_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (_, episodes) = show("Severance", 3).await?;
    create!(UserItem { user_id: user.id, item_id: episodes[0].id, position_ms: 100_000, last_played_at: at(-600)? }).await?;
    create!(UserItem { user_id: user.id, item_id: episodes[1].id, played: true, last_played_at: at(-300)? }).await?;
    SeriesProgress::rebuild().await?;
    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Episode 3");

    // A progress report on episode 1 puts the show's cursor back on it, at its new position (without a runtime, Jellyfin marks it played).
    Item::query().filter(Item::id.eq(episodes[0].id)).update().runtime_seconds(Some(3000)).await?;
    app.post(format!("/PlayingItems/{}/Progress?positionTicks=3000000000", episodes[0].id.simple())).header("authorization", auth(&token)).await.assert_no_content();
    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Episode 1");
    Ok(())
}

#[laravel::test]
async fn marking_a_show_or_a_season_marks_its_episodes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (series, episodes) = show("Severance", 3).await?;
    let season = episodes[0].parent_id.unwrap();
    create!(UserItem { user_id: user.id, item_id: episodes[0].id, position_ms: 100_000, last_played_at: at(-60)? }).await?;
    SeriesProgress::rebuild().await?;
    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);

    app.post(format!("/UserPlayedItems/{}", series.id.simple())).header("authorization", auth(&token)).await.assert_ok();
    for episode in &episodes {
        app.get(format!("/UserItems/{}/UserData", episode.id.simple())).header("authorization", auth(&token)).await.assert_ok()
            .assert_json_path("Played", true);
    }
    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    app.get("/shows/next_up").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);

    app.delete(format!("/UserPlayedItems/{}", season.simple())).header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("Played", false);
    for episode in &episodes {
        app.get(format!("/UserItems/{}/UserData", episode.id.simple())).header("authorization", auth(&token)).await.assert_ok()
            .assert_json_path("Played", false);
    }
    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn next_up_pages_and_counts_as_asked(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    for n in 0..5i64 {
        let (_, episodes) = show(&format!("Show {n}"), 2).await?;
        create!(UserItem { user_id: user.id, item_id: episodes[0].id, played: true, last_played_at: at(n)? }).await?;
    }
    SeriesProgress::rebuild().await?;

    app.get("/Shows/NextUp?StartIndex=2&Limit=2").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 2)
        .assert_json_path("TotalRecordCount", 5)
        .assert_json_path("StartIndex", 2);
    app.get("/Shows/NextUp?page=2&per_page=2").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 2)
        .assert_json_path("StartIndex", 2);
    app.get("/Shows/NextUp?Limit=0").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 5);
    app.get("/Shows/NextUp?EnableTotalRecordCount=false").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 5)
        .assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn resume_mixes_a_movie_and_a_show_by_date(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let movie = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 5400 }).await?;
    create!(UserItem { user_id: user.id, item_id: movie.id, position_ms: 120_000, last_played_at: at(-3600)? }).await?;
    let (_, episodes) = show("Severance", 2).await?;
    create!(UserItem { user_id: user.id, item_id: episodes[0].id, position_ms: 60_000, last_played_at: at(-60)? }).await?;
    SeriesProgress::rebuild().await?;

    app.get("/user_items/resume").header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 2)
        .assert_json_path("Items.0.Name", "Episode 1")
        .assert_json_path("Items.1.Name", "Heat");
    Ok(())
}

#[laravel::test]
async fn adjacent_to_keeps_the_episode_and_its_neighbours(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (series, eps) = show("Adjacent", 4).await?;
    let url = |at: &Item| format!("/Shows/{}/Episodes?adjacentTo={}", series.id.simple(), at.id.simple());
    app.get(url(&eps[0])).header("authorization", auth(&token)).await.assert_ok().assert_json_count_at("Items", 2).assert_json_path("TotalRecordCount", 2);
    app.get(url(&eps[2])).header("authorization", auth(&token)).await.assert_ok().assert_json_count_at("Items", 3);
    app.get(url(&series)).header("authorization", auth(&token)).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn episodes_start_item_id(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let (series, eps) = show("Start", 5).await?;
    let url = |start: &Item| format!("/Shows/{}/Episodes?startItemId={}", series.id.simple(), start.id.simple());
    app.get(url(&eps[1])).header("authorization", auth(&token)).await.assert_ok()
        .assert_json_count_at("Items", 4)
        .assert_json_path("TotalRecordCount", 4)
        .assert_json_path("Items.0.Name", "Episode 2");
    app.get(url(&series)).header("authorization", auth(&token)).await.assert_ok().assert_json_count_at("Items", 5);
    Ok(())
}

#[laravel::test]
async fn upcoming_starts_yesterday_pages_and_scopes_to_the_parent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let token = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await.json()["AccessToken"].as_str().unwrap().to_owned();
    let series = create!(Item { kind: "Series", name: "Severance", sort_name: "Severance", original_language: "en" }).await?;
    let today = laravel::time::today();
    let yesterday = today.minus(1.days());
    let old = today.minus(3.days());
    for (name, premiere) in [("Old", old), ("Yesterday", yesterday), ("Today", today)] {
        create!(Item { parent_id: series.id, series_id: series.id, kind: "Episode", name, sort_name: name, premiere_date: Some(premiere) }).await?;
    }
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    get("/Shows/Upcoming".into()).await.assert_ok().assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Name", "Yesterday");
    get(format!("/Shows/Upcoming?ParentId={}&StartIndex=1", series.id.simple())).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Today");
    Ok(())
}

#[laravel::test]
async fn episodes_by_unknown_season_id_are_not_found_and_missing_ones_are_none(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let token = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await.json()["AccessToken"].as_str().unwrap().to_owned();
    let series = create!(Item { kind: "Series", name: "Severance", sort_name: "Severance", original_language: "en" }).await?;
    create!(Item { parent_id: series.id, series_id: series.id, kind: "Episode", name: "One", sort_name: "One", listing_position: Some(1) }).await?;
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    let show = series.id.simple();
    get(format!("/Shows/{show}/Episodes?seasonId={}", series.id.simple())).await.assert_status(404);
    get(format!("/Shows/{show}/Episodes?isMissing=true")).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    get(format!("/Shows/{show}/Episodes?isMissing=false&sortBy=Random")).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    Ok(())
}

#[laravel::test]
async fn seasons_filter_specials_missing_and_adjacency(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let token = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await.json()["AccessToken"].as_str().unwrap().to_owned();
    let series = create!(Item { kind: "Series", name: "Severance", sort_name: "Severance", original_language: "en" }).await?;
    let mut seasons = Vec::new();
    for number in [0, 1, 2] {
        seasons.push(create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: format!("Season {number}"), sort_name: format!("Season {number}"), index_number: Some(number) }).await?);
    }
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    let show = series.id.simple();
    get(format!("/Shows/{show}/Seasons?isSpecialSeason=true")).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    get(format!("/Shows/{show}/Seasons?isSpecialSeason=false")).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    get(format!("/Shows/{show}/Seasons?isMissing=true")).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    get(format!("/Shows/{show}/Seasons?adjacentTo={}", seasons[1].id.simple())).await.assert_ok().assert_json_path("TotalRecordCount", 3);
    Ok(())
}
