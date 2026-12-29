use larafin_db::{Item, Library};
use larafin_scan::scan;
use laravel::model::create;
use laravel::testing::prelude::*;

fn root(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("naming-{}-{name}", std::process::id()))
}

/// A media folder `name` holding the empty files given, and a fake ffprobe.
fn media_app(name: &str, files: &[&str]) -> Application {
    let root = root(name);
    let _ = std::fs::remove_dir_all(&root);
    for file in files {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "").unwrap();
    }
    let probe = root.join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\"}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure()
        .with_envs([
            ("MEDIA_ROOT", root.to_str().unwrap()),
            ("FFPROBE", probe.to_str().unwrap()),
        ])
        .create()
}

fn films_app() -> Application {
    media_app(
        "films",
        &[
            "movies/Le Film [2019] [1080p].mkv",
            "movies/Dune (2021)/Dune (2021).mkv",
            "movies/Dune (2021)/Dune (2021).trailer.mkv",
            "movies/Dune (2021)/sample/clip.mkv",
            "movies/Two (2001)/Two (2001) part a.mkv",
            "movies/Two (2001)/Two (2001) part b.mkv",
            "movies/Disc (2003)/VIDEO_TS/VTS_01_1.vob",
        ],
    )
}

fn shows_app() -> Application {
    media_app(
        "shows",
        &[
            "tv/Show (2020)/Season 2/05 - Title.mkv",
            "tv/Show (2020)/Season 2/Show Episode 6.mkv",
            "tv/Show (2020)/Specials/Show 0x01.mkv",
            "tv/Anime/Season 1/[Group] Anime - 112 [1080p].mkv",
        ],
    )
}

#[laravel::test(app = films_app)]
async fn movies_are_named_stacked_and_extras_skipped_as_jellyfin(_app: Application) -> laravel::Result<()> {
    let films = create!(Library {
        name: "Films",
        kind: "movies",
        paths: laravel::db::Json(vec!["movies".into()])
    })
    .await?;
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 3);

    let film = Item::query().filter(Item::name.eq("Le Film")).first_or_fail().await?;
    assert_eq!(film.year, Some(2019));
    let two = Item::query().with(Item::media).filter(Item::name.eq("Two (2001)")).first_or_fail().await?;
    assert_eq!(
        two.media_data().unwrap().additional_parts,
        ["movies/Two (2001)/Two (2001) part b.mkv"]
    );
    assert_eq!(Item::query().filter(Item::name.eq("Dune (2021)")).count().await?, 1);

    std::fs::remove_dir_all(root("films"))?;
    Ok(())
}

/// The season and episode numbers of the episode stored at `path`.
async fn numbers(path: &str) -> laravel::Result<(Option<i32>, Option<i32>)> {
    let ep = Item::query().filter(Item::path.eq(path)).first_or_fail().await?;
    Ok((ep.parent_index_number, ep.index_number))
}

#[laravel::test(app = shows_app)]
async fn episodes_are_numbered_as_jellyfin(_app: Application) -> laravel::Result<()> {
    let shows = create!(Library {
        name: "Shows",
        kind: "tvshows",
        paths: laravel::db::Json(vec!["tv".into()]),
        options: serde_json::json!({ "SeasonZeroDisplayName": "Bonus" })
    })
    .await?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 4);
    // The library's season zero name, as Jellyfin's SeasonResolver.
    Item::query().filter(Item::kind.eq("Season")).filter(Item::index_number.eq(0)).filter(Item::name.eq("Bonus")).first_or_fail().await?;
    // The dashboard's sort words, read again once the system section is saved.
    // Tests run side by side: the defaults stay, with one word no other test uses.
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("system", &serde_json::json!({ "SortRemoveWords": ["the", "a", "an", "zz"] })).await?;
    assert_eq!(larafin_db::current_sort_rules().await?.key("Zz Monde"), "monde");
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("system", &serde_json::json!({})).await?;
    assert_eq!(larafin_db::SortRules::default().key("Zz Monde"), "zz monde");

    assert_eq!(
        numbers("tv/Show (2020)/Season 2/05 - Title.mkv").await?,
        (Some(2), Some(5))
    );
    assert_eq!(
        numbers("tv/Show (2020)/Season 2/Show Episode 6.mkv").await?,
        (Some(2), Some(6))
    );
    assert_eq!(
        numbers("tv/Show (2020)/Specials/Show 0x01.mkv").await?,
        (Some(0), Some(1))
    );
    assert_eq!(
        numbers("tv/Anime/Season 1/[Group] Anime - 112 [1080p].mkv").await?,
        (Some(1), Some(112))
    );

    std::fs::remove_dir_all(root("shows"))?;
    Ok(())
}
