use app::models::{Genre, Item, ItemPerson, Library, Person, User, UserItem, LazyJson};
use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// A movie, and a series with a season and an episode, in one library; the user has started the movie.
async fn seed() -> laravel::Result<(User, Library, Item, Item, Item)> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 5400 }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    let episode = create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: "Good News", sort_name: "Good News", index_number: 1, parent_index_number: 1 }).await?;
    create!(UserItem { user_id: user.id, item_id: movie.id, position_ms: 120_000 }).await?;
    Ok((user, library, movie, series, episode))
}

#[laravel::test]
async fn genres_and_similar_follow_the_shared_genre(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    let comedy = create!(Genre { name: "Comedy" }).await?;
    let first = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let second = create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral" }).await?;
    let third = create!(Item { library_id: library.id, kind: "Movie", name: "Hot Fuzz", sort_name: "Hot Fuzz" }).await?;
    first.genres().attach(&drama).await?;
    second.genres().attach(&drama).await?;
    third.genres().attach(&comedy).await?;
    let token = token(&app, &user).await;
    app.get("/Genres").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get(format!("/Items/{}/Similar", first.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_count_at("Items", 1);
    Ok(())
}

#[laravel::test]
async fn similar_ranks_a_shared_director_first_and_skips_episodes(app: Application) -> laravel::Result<()> {
    let (user, library, movie, mut series, episode) = seed().await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    let mann = create!(Person { name: "Michael Mann" }).await?;
    let genre_only = create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral" }).await?;
    let same_director = create!(Item { library_id: library.id, kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let other = create!(Item { library_id: library.id, kind: "Series", name: "Lost", sort_name: "Lost", tags: LazyJson::from(vec!["mystery".to_owned()]) }).await?;
    update!(series { tags: Some(LazyJson::from(vec!["mystery".to_owned()])) }).await?;
    movie.genres().attach(&drama).await?;
    genre_only.genres().attach(&drama).await?;
    movie.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    same_director.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    app.get(format!("/Items/{}/Similar", movie.id.simple())).header("authorization", &auth).await.assert_ok()
        .assert_json_path("Items.0.Name", "Thief").assert_json_path("Items.1.Name", "Collateral").assert_json_count_at("Items", 2);
    app.get(format!("/Shows/{}/Similar", series.id.simple())).header("authorization", &auth).await.assert_ok()
        .assert_json_path("Items.0.Id", other.id.simple().to_string()).assert_json_count_at("Items", 1);
    app.get(format!("/Items/{}/Similar", episode.id.simple())).header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn similar_follows_an_edited_tag(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let mut other = create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral" }).await?;
    update!(movie { tags: Some(LazyJson::from(vec!["heist".to_owned()])) }).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    let similar = format!("/Items/{}/Similar", movie.id.simple());
    app.get(&similar).header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    update!(other { tags: Some(LazyJson::from(vec!["heist".to_owned()])) }).await?;
    app.get(&similar).header("authorization", &auth).await.assert_ok()
        .assert_json_path("Items.0.Name", "Collateral").assert_json_count_at("Items", 1);
    update!(other { tags: Some(LazyJson::from(vec!["noir".to_owned()])) }).await?;
    app.get(&similar).header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn similar_finds_an_item_created_with_tags(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    update!(movie { tags: Some(LazyJson::from(vec!["heist".to_owned()])) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral", tags: LazyJson::from(vec!["heist".to_owned()]) }).await?;
    let token = token(&app, &user).await;
    app.get(format!("/Items/{}/Similar", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Collateral").assert_json_count_at("Items", 1);
    Ok(())
}

#[laravel::test]
async fn similar_limit_counts_only_movies_and_episodes_do_not_take_its_slots(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    let pacino = create!(Person { name: "Al Pacino" }).await?;
    let heat = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let collateral = create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral" }).await?;
    heat.genres().attach(&drama).await?;
    collateral.genres().attach(&drama).await?;
    heat.people().attach([(&pacino, joined!(ItemPerson { kind: "Actor" }))]).await?;
    // Each episode outscores the movie (15 against 10), but the kind filter must run before the limit keeps 3 candidates.
    for name in ["Pilot", "Two", "Three"] {
        let episode = create!(Item { library_id: library.id, kind: "Episode", name, sort_name: name }).await?;
        episode.people().attach([(&pacino, joined!(ItemPerson { kind: "Actor" }))]).await?;
    }
    let token = token(&app, &user).await;
    app.get(format!("/Items/{}/Similar?limit=1", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Collateral").assert_json_count_at("Items", 1);
    Ok(())
}

#[laravel::test]
async fn search_hints_match_the_name_prefix(app: Application) -> laravel::Result<()> {
    let (user, ..) = seed().await?;
    let token = token(&app, &user).await;
    app.get("/Search/Hints?searchTerm=hea").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SearchHints.0.Name", "Heat");
    app.get("/Search/Hints").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(400);
    Ok(())
}

#[laravel::test]
async fn search_term_matches_items_and_persons_through_the_search_index(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien" }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    create!(Person { name: "Charlie Chaplin" }).await?;
    create!(Person { name: "Sigourney Weaver" }).await?;
    let token = token(&app, &user).await;
    app.get("/Items?SearchTerm=lie&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Name", "Charlie Chaplin").assert_json_path("Items.1.Name", "Alien");
    app.get("/Items?SearchTerm=lie&Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Alien");
    app.get("/Persons?SearchTerm=lie").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Charlie Chaplin");
    Ok(())
}

#[laravel::test]
async fn filters_list_genres_and_theme_media_is_empty(app: Application) -> laravel::Result<()> {
    let (user, library, movie, ..) = seed().await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    movie.genres().attach(&drama).await?;
    let token = token(&app, &user).await;
    app.get(format!("/Items/Filters?parentId={}", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Genres.0", "Drama");
    app.get(format!("/Items/{}/ThemeMedia", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("ThemeVideosResult.TotalRecordCount", 0);
    app.get("/Items/Counts").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("MovieCount", 1).assert_json_path("SeriesCount", 1);
    for path in ["/Channels", "/LiveTv/Channels"] {
        app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    }
    Ok(())
}

#[laravel::test]
async fn studios_are_aggregated_and_filter_items(app: Application) -> laravel::Result<()> {
    let (user, _, mut movie, mut series, _) = seed().await?;
    update!(movie { studios: LazyJson::from(vec!["Warner Bros.".to_owned()]) }).await?;
    update!(series { studios: LazyJson::from(vec!["Apple TV+".to_owned(), "Warner Bros.".to_owned()]) }).await?;
    let token = token(&app, &user).await;
    let studios = app.get("/Studios").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    studios.assert_json_path("TotalRecordCount", 2).assert_json_path("Items.1.Name", "Warner Bros.");
    let warner = studios.json()["Items"][1]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items?StudioIds={warner}&Recursive=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_json_path("TotalRecordCount", 2);
    app.get("/Items?Studios=Apple%20TV%2B&Fields=Studios&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Studios.0.Id", studios.json()["Items"][0]["Id"].clone());
    Ok(())
}

#[laravel::test]
async fn search_folds_accents_and_case_and_reads_the_original_title(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Amélie", sort_name: "Amélie" }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "U-96", sort_name: "U-96", original_title: "Das Boot" }).await?;
    let token = token(&app, &user).await;
    for term in ["AMELIE", "amélie", "Amélie"] {
        app.get(format!("/Items?SearchTerm={term}&Recursive=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Items.0.Name", "Amélie");
        app.get(format!("/Search/Hints?searchTerm={term}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("SearchHints.0.Name", "Amélie");
    }
    app.get("/Items?SearchTerm=boot&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Items.0.Name", "U-96");
    Ok(())
}

#[laravel::test]
async fn search_orders_exact_prefix_word_then_the_rest(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    for name in ["Zeta Heat", "Big Heat Wave", "Heat Wave", "Heat"] {
        create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name }).await?;
    }
    let token = token(&app, &user).await;
    let names = ["Heat", "Heat Wave", "Big Heat Wave", "Zeta Heat"];
    let items = app.get("/Items?SearchTerm=heat&Recursive=true&SortBy=SortName").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    let hints = app.get("/Search/Hints?searchTerm=heat").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    for (i, name) in names.iter().enumerate() {
        assert_eq!(items["Items"][i]["Name"], *name);
        assert_eq!(hints["SearchHints"][i]["Name"], *name);
    }
    // Like Jellyfin, the hints count only the candidates kept.
    app.get("/Search/Hints?searchTerm=heat&Limit=2").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("TotalRecordCount", 2);
    Ok(())
}

#[laravel::test]
async fn items_search_keeps_only_the_requested_types(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Solaris Film", sort_name: "Solaris Film" }).await?;
    create!(Item { library_id: library.id, kind: "Series", name: "Solaris Show", sort_name: "Solaris Show" }).await?;
    let token = token(&app, &user).await;
    app.get("/Items?searchTerm=solaris&Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Type", "Movie");
    Ok(())
}

#[laravel::test]
async fn search_hints_include_people_genres_studios_and_episode_fields(app: Application) -> laravel::Result<()> {
    let (user, library, _, series, episode) = seed().await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Studio Film", sort_name: "Studio Film", studios: LazyJson::from(vec!["Warner Bros".to_owned()]) }).await?;
    create!(Person { name: "Goodman Actor" }).await?;
    create!(Person { name: "Zoé Néel" }).await?;
    create!(Genre { name: "Goodness" }).await?;
    create!(Genre { name: "Comédie" }).await?;
    let token = token(&app, &user).await;
    let hints = app.get("/Search/Hints?searchTerm=good").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    let found = hints["SearchHints"].as_array().unwrap().clone();
    let kind = |k: &str| found.iter().find(|h| h["Type"] == k).unwrap_or_else(|| panic!("no {k} hint")).clone();
    assert_eq!(kind("Person")["Name"], "Goodman Actor");
    assert_eq!(kind("Genre")["Name"], "Goodness");
    let ep = kind("Episode");
    assert_eq!(ep["Series"], "Severance");
    assert_eq!((ep["IndexNumber"].as_i64(), ep["ParentIndexNumber"].as_i64(), ep["MediaType"].as_str(), ep["IsFolder"].as_bool()), (Some(1), Some(1), Some("Video"), None));
    assert_eq!(ep["Id"], episode.id.simple().to_string());
    // Like Jellyfin's clean names, a search ignores the accents of people and genres.
    for (term, name) in [("zoe%20neel", "Zoé Néel"), ("comedie", "Comédie")] {
        app.get(format!("/Search/Hints?searchTerm={term}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("SearchHints.0.Name", name);
    }
    let studios = app.get("/Search/Hints?searchTerm=warner").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(studios["SearchHints"].as_array().unwrap().iter().any(|h| h["Type"] == "Studio" && h["Name"] == "Warner Bros"));
    let _ = series;
    Ok(())
}

#[laravel::test]
async fn user_data_keys_follow_provider_ids_as_jellyfin(app: Application) -> laravel::Result<()> {
    let (user, _, mut movie, mut series, episode) = seed().await?;
    let ids = |pairs: &[(&str, &str)]| Some(LazyJson::from(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::BTreeMap<_, _>>()));
    update!(series { provider_ids: ids(&[("Tvdb", "95011"), ("Imdb", "tt11280740")]) }).await?;
    update!(movie { provider_ids: ids(&[("Imdb", "tt0113277"), ("Tmdb", "949")]) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    for (item, key) in [(episode.id, "95011001001".to_owned()), (movie.id, "949".to_owned()), (series.id, "95011".to_owned())] {
        app.get(format!("/UserItems/{}/UserData", item.simple())).header("authorization", &auth).await.assert_ok().assert_json_path("Key", key);
    }
    Ok(())
}

#[laravel::test]
async fn music_user_data_keys_follow_jellyfin(app: Application) -> laravel::Result<()> {
    let (user, library, ..) = seed().await?;
    let ids = |pairs: &[(&str, &str)]| Some(LazyJson::from(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::BTreeMap<_, _>>()));
    let by = |name: &str| Some(LazyJson::from(vec![name.to_owned()]));
    let mut artist = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Björk", sort_name: "bjork" }).await?;
    let mut album = create!(Item { library_id: library.id, parent_id: artist.id, kind: "MusicAlbum", name: "Debut", sort_name: "debut", artists: by("Björk") }).await?;
    let track = create!(Item { library_id: library.id, parent_id: album.id, kind: "Audio", name: "Human Behaviour", sort_name: "human", index_number: 2, parent_index_number: 1, artists: by("Björk") }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let key = |id: laravel::str::Uuid| app.get(format!("/UserItems/{}/UserData", id.simple())).header("authorization", &auth);
    key(artist.id).await.assert_ok().assert_json_path("Key", "Artist-Bjork");
    key(album.id).await.assert_ok().assert_json_path("Key", "Björk-Debut");
    key(track.id).await.assert_ok().assert_json_path("Key", "Björk-Debut-0001-0002Human Behaviour");
    let unnamed = create!(Item { library_id: library.id, parent_id: artist.id, kind: "MusicAlbum", name: "", sort_name: "", artists: by("Björk") }).await?;
    let loose = create!(Item { library_id: library.id, parent_id: unnamed.id, kind: "Audio", name: "Venus", sort_name: "venus", index_number: 1 }).await?;
    key(loose.id).await.assert_ok().assert_json_path("Key", "Björk-0001Venus");
    update!(artist { provider_ids: ids(&[("MusicBrainzArtist", "ab-12")]) }).await?;
    update!(album { provider_ids: ids(&[("MusicBrainzAlbum", "al-1"), ("MusicBrainzReleaseGroup", "rg-1")]) }).await?;
    key(artist.id).await.assert_ok().assert_json_path("Key", "Artist-Musicbrainz-ab-12");
    key(album.id).await.assert_ok().assert_json_path("Key", "MusicAlbum-MusicBrainzReleaseGroup-rg-1");
    Ok(())
}

#[laravel::test]
async fn name_lists_count_items_and_carry_jellyfin_fields(app: Application) -> laravel::Result<()> {
    let (user, _, mut movie, mut series, mut episode) = seed().await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    // The episode repeats its series' genre and studio: counted once.
    for item in [&movie, &series, &episode] {
        item.genres().attach(&drama).await?;
    }
    update!(movie { studios: LazyJson::from(vec!["A24".to_owned()]) }).await?;
    update!(series { studios: LazyJson::from(vec!["A24".to_owned()]) }).await?;
    update!(episode { studios: LazyJson::from(vec!["A24".to_owned()]) }).await?;
    create!(Person { name: "Ana de Armas" }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let counted = app.get("/Genres?includeItemTypes=Movie").header("authorization", &auth).await.assert_ok().json();
    let counts = &counted["Items"][0];
    assert_eq!((counts["MovieCount"].as_u64(), counts["SeriesCount"].as_u64(), counts["EpisodeCount"].as_u64(), counts["ChildCount"].as_u64()), (Some(1), Some(1), Some(1), Some(3)));
    let plain = app.get("/Genres").header("authorization", &auth).await.assert_ok().json();
    assert!(plain["Items"][0]["MovieCount"].is_null());
    let studios = app.get("/Studios").header("authorization", &auth).await.assert_ok().json();
    let a24 = &studios["Items"][0];
    let counted = app.get("/Studios?fields=ItemCounts").header("authorization", &auth).await.assert_ok().json();
    let counts = &counted["Items"][0];
    assert_eq!((counts["MovieCount"].as_u64(), counts["SeriesCount"].as_u64(), counts["EpisodeCount"].as_u64()), (Some(1), Some(1), Some(1)));
    assert_eq!(a24["UserData"]["Key"], "Studio-A24");
    assert!(a24.get("ChannelId").is_some_and(|c| c.is_null()) && a24.get("IsFolder").is_none());
    let persons = app.get("/Persons").header("authorization", &auth).await.assert_ok().json();
    let ana = &persons["Items"][0];
    assert!(ana["PrimaryImageTag"].is_null());
    assert_eq!(ana["UserData"]["Key"], "Person-Ana de Armas");
    Ok(())
}

#[laravel::test]
async fn name_bounds_with_a_term_keep_their_results(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    for name in ["Star Wars", "Stargate", "The Star", "Alien Star", "2001 Star"] {
        create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: app::models::SortRules::default().key(name) }).await?;
    }
    let token = token(&app, &user).await;
    let names = |path: &str| {
        let (app, token) = (&app, &token);
        let path = path.to_owned();
        async move {
            let body = app.get(path).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json();
            body["Items"].as_array().unwrap().iter().map(|i| i["Name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        }
    };
    assert_eq!(names("/Items?Recursive=true&SearchTerm=star&NameStartsWith=S&SortBy=SortName").await, ["Star Wars", "Stargate", "The Star"]);
    assert_eq!(names("/Items?Recursive=true&SearchTerm=star&NameLessThan=A&SortBy=SortName").await, ["2001 Star"]);
    assert_eq!(names("/Items?Recursive=true&SearchTerm=star&NameStartsWithOrGreater=s&SortBy=SortName").await, ["Star Wars", "Stargate", "The Star"]);
    Ok(())
}

#[laravel::test]
async fn items_filter_by_year_and_name_bounds_and_sort_by_critic_rating(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    for (name, year, critic) in [("Alien", 1979, 98.0), ("Brazil", 1985, 98.0), ("Casino", 1995, 80.0), ("Zodiac", 2007, 90.0)] {
        create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name.to_lowercase(), year: year, critic_rating: critic }).await?;
    }
    let token = token(&app, &user).await;
    let names = |path: &str| {
        let (app, token) = (&app, &token);
        let path = path.to_owned();
        async move {
            let body = app.get(path).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json();
            body["Items"].as_array().unwrap().iter().map(|i| i["Name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        }
    };
    assert_eq!(names("/Items?Recursive=true&Years=1985,2007&SortBy=SortName").await, ["Brazil", "Zodiac"]);
    assert_eq!(names("/Items?Recursive=true&NameLessThan=C&SortBy=SortName").await, ["Alien", "Brazil"]);
    assert_eq!(names("/Items?Recursive=true&NameStartsWithOrGreater=c&SortBy=SortName").await, ["Casino", "Zodiac"]);
    // Ties on the rating fall back to SortName, in the same direction.
    assert_eq!(names("/Items?Recursive=true&SortBy=CriticRating,SortName&SortOrder=Descending").await, ["Brazil", "Alien", "Zodiac", "Casino"]);
    Ok(())
}

#[laravel::test]
async fn name_routes_count_episodes_through_their_series(app: Application) -> laravel::Result<()> {
    let (user, _, movie, mut series, _) = seed().await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    movie.genres().attach(&drama).await?;
    series.genres().attach(&drama).await?;
    update!(series { studios: LazyJson::from(vec!["A24".to_owned()]) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    // The episode carries neither the genre nor the studio: it counts through its series.
    let genre = app.get("/Genres/Drama").header("authorization", &auth).await.assert_ok().json();
    assert_eq!((genre["MovieCount"].as_u64(), genre["SeriesCount"].as_u64(), genre["EpisodeCount"].as_u64()), (Some(1), Some(1), Some(1)));
    let studio = app.get("/Studios/A24").header("authorization", &auth).await.assert_ok().json();
    assert_eq!((studio["MovieCount"].as_u64(), studio["SeriesCount"].as_u64(), studio["EpisodeCount"].as_u64()), (Some(0), Some(1), Some(1)));
    Ok(())
}

#[laravel::test]
async fn intros_are_empty_without_an_intros_extension(app: Application) -> laravel::Result<()> {
    let (user, _, movie, _, _) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/Users/{}/Items/{}/Intros", user.id.simple(), movie.id.simple())).header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 0).assert_json_path("TotalRecordCount", 0);
    app.get(format!("/Items/{}/Intros", laravel::str::Uuid::new_v4().simple())).header("authorization", &auth).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn hints_page_after_start_index_and_total_counts_all_matches(app: Application) -> laravel::Result<()> {
    let (user, _, _, _, _) = seed().await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    app.get("/Search/Hints?searchTerm=e").header("authorization", auth.clone()).await.assert_ok().assert_json_path("TotalRecordCount", 4);
    app.get("/Search/Hints?searchTerm=e&StartIndex=2").header("authorization", auth.clone()).await.assert_ok()
        .assert_json_path("TotalRecordCount", 4).assert_json_count_at("SearchHints", 2);
    app.get("/Search/Hints?searchTerm=e&IncludeMedia=false").header("authorization", auth).await.assert_ok().assert_json_count_at("SearchHints", 0);
    Ok(())
}

#[laravel::test]
async fn years_are_recursive_unless_asked_otherwise(app: Application) -> laravel::Result<()> {
    let (user, library, _, series, _) = seed().await?;
    create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Episode", name: "Old", sort_name: "Old", year: Some(1996) }).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    app.get("/Years").header("authorization", auth).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    Ok(())
}

#[laravel::test]
async fn trailers_answer_for_the_user_asked(app: Application) -> laravel::Result<()> {
    let (mut admin, library, _, _, _) = seed().await?;
    update!(admin { is_admin: true }).await?;
    let other = User::factory().create().await?;
    let trailer = create!(Item { library_id: library.id, kind: "Trailer", name: "Heat trailer", sort_name: "Heat trailer" }).await?;
    create!(UserItem { user_id: other.id, item_id: trailer.id, is_favorite: true }).await?;
    let token = token(&app, &admin).await;
    app.get(format!("/Trailers?userId={}", other.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.UserData.IsFavorite", true);
    Ok(())
}

#[laravel::test]
async fn genre_asked_by_slug_or_name_is_kept_as_jellyfin_creates_it(app: Application) -> laravel::Result<()> {
    let (user, _, _, _, _) = seed().await?;
    let auth = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", auth);
    app.get("/Genres/Film-Noir").header("authorization", &auth).await.assert_ok().assert_json_path("Name", "Film-Noir");
    assert!(Genre::query().filter(Genre::name.eq("Film-Noir")).exists().await?);
    Ok(())
}

#[laravel::test]
async fn similar_tracks_leave_out_the_excluded_artists(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["music".into()]) }).await?;
    let by = |name: &str| Some(LazyJson::from(vec![name.to_owned()]));
    let rock = create!(Genre { name: "Rock" }).await?;
    let artist = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Björk", sort_name: "bjork" }).await?;
    let track = create!(Item { library_id: library.id, kind: "Audio", name: "Track", sort_name: "track", artists: by("Björk") }).await?;
    let same_artist = create!(Item { library_id: library.id, kind: "Audio", name: "Hyper", sort_name: "hyper", artists: by("Björk") }).await?;
    let other = create!(Item { library_id: library.id, kind: "Audio", name: "Kept", sort_name: "kept", artists: by("Other") }).await?;
    for item in [&track, &same_artist, &other] {
        item.genres().attach(&rock).await?;
    }
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/Items/{}/Similar", track.id.simple())).header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 2);
    app.get(format!("/Items/{}/Similar?excludeArtistIds={}", track.id.simple(), artist.id.simple())).header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 1);
    assert_eq!(app.get(format!("/Items/{}/Similar?excludeArtistIds={}", track.id.simple(), artist.id.simple())).header("authorization", &auth).await.assert_ok().json()["Items"][0]["Name"], "Kept");
    Ok(())
}
