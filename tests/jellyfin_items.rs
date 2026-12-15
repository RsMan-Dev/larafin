use app::models::{Item, ItemPerson, Library, Person, SeriesProgress, Stored, User, UserItem, LazyJson};
use laravel::model::{create, joined};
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
async fn user_views_lists_each_library_once(app: Application) -> laravel::Result<()> {
    let (user, library, ..) = seed().await?;
    let token = token(&app, &user).await;
    app.get("/user_views").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.CollectionType", "movies")
        .assert_json_path("Items.0.Id", library.id.simple().to_string().as_str());
    app.get(format!("/items/{}", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Type", "CollectionFolder")
        .assert_json_path("ChildCount", 2);
    Ok(())
}

#[laravel::test]
async fn a_user_limited_to_other_folders_sees_none_of_the_library(app: Application) -> laravel::Result<()> {
    let (mut user, library, movie, series, _) = seed().await?;
    let other = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let policy = app::models::UserPolicy { enable_all_folders: false, enabled_folders: vec![other.id.simple().to_string()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/user_views").header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.Id", other.id.simple().to_string().as_str());
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    app.get("/user_items/resume").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    for id in [movie.id, library.id] {
        app.get(format!("/items/{}", id.simple())).header("authorization", &auth).await.assert_not_found();
    }
    app.get(format!("/shows/{}/seasons", series.id.simple())).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_limited_user_sees_collections_of_their_libraries_and_counts_them(app: Application) -> laravel::Result<()> {
    let (mut user, library, movie, ..) = seed().await?;
    let other = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let boxes = create!(Library { name: "Collections", kind: "boxsets", paths: laravel::db::Json(vec![]) }).await?;
    let mine = create!(Item { library_id: boxes.id, kind: "BoxSet", name: "Mine", sort_name: "Mine" }).await?;
    let foreign = create!(Item { library_id: other.id, kind: "Movie", name: "Elsewhere", sort_name: "Elsewhere" }).await?;
    let theirs = create!(Item { library_id: boxes.id, kind: "BoxSet", name: "Theirs", sort_name: "Theirs" }).await?;
    mine.members().attach(vec![movie.id]).await?;
    theirs.members().attach(vec![foreign.id]).await?;
    Item::refresh_members(vec![mine.id, theirs.id]).await?;
    let policy = app::models::UserPolicy { enable_all_folders: false, enabled_folders: vec![library.id.simple().to_string()], enable_collection_management: true, ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/items/{}", mine.id.simple())).header("authorization", &auth).await.assert_ok();
    app.get(format!("/items/{}", theirs.id.simple())).header("authorization", &auth).await.assert_not_found();
    // As Jellyfin 12.4, a collection opens by its id through its members but, outside the user's libraries, is neither counted nor listed:
    // the movie, the series, its season and episode, and the one library folder.
    app.get("/items/counts").header("authorization", &auth).await.assert_ok()
        .assert_json_path("BoxSetCount", 0)
        .assert_json_path("ItemCount", 5)
        .assert_json_missing_path("AudioBookCount");
    app.delete(format!("/items/{}", mine.id.simple())).header("authorization", &auth).await.assert_no_content();
    Ok(())
}

#[laravel::test]
async fn blocked_and_allowed_tags_follow_the_series_down(app: Application) -> laravel::Result<()> {
    let (mut user, _library, movie, mut series, episode) = seed().await?;
    laravel::model::update!(series { tags: Some(LazyJson::from(vec!["adult".into()])) }).await?;
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.Id", movie.id.simple().to_string().as_str());
    app.get(format!("/items/{}", episode.id.simple())).header("authorization", &auth).await.assert_not_found();
    app.get(format!("/shows/{}/seasons", series.id.simple())).header("authorization", &auth).await.assert_not_found();
    let policy = app::models::UserPolicy { allowed_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 3);
    app.get(format!("/items/{}", movie.id.simple())).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn tag_added_by_metadata_update_hides_the_movie(app: Application) -> laravel::Result<()> {
    let (mut user, _library, movie, _series, _episode) = seed().await?;
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true&includeItemTypes=Movie").header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.Id", movie.id.simple().to_string().as_str());
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post(format!("/Items/{}", movie.id.simple())).header("authorization", &admin_auth).json(serde_json::json!({ "Tags": ["adult"] })).await.assert_no_content();
    app.get("/items?recursive=true&includeItemTypes=Movie").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn tag_added_to_a_series_hides_its_episodes(app: Application) -> laravel::Result<()> {
    let (mut user, _library, _movie, series, _episode) = seed().await?;
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true&includeItemTypes=Episode").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 1);
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin_auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    app.post(format!("/Items/{}", series.id.simple())).header("authorization", &admin_auth).json(serde_json::json!({ "Tags": ["adult"] })).await.assert_no_content();
    app.get("/items?recursive=true&includeItemTypes=Episode").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn blocked_tags_ignore_case_and_accents(app: Application) -> laravel::Result<()> {
    let (mut user, library, mut movie, ..) = seed().await?;
    laravel::model::update!(movie { tags: Some(LazyJson::from(vec!["horreur".into()])) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien", tags: Some(LazyJson::from(vec!["Hôrreur".into()])) }).await?;
    let free = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true&tags=HORREUR!|Western").header("authorization", &free).await.assert_ok().assert_json_count_at("Items", 2);
    let policy = app::models::UserPolicy { blocked_tags: vec!["Horreur".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true&includeItemTypes=Movie").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn blocked_tags_follow_music_and_photo_albums_down(app: Application) -> laravel::Result<()> {
    let (mut user, _library, movie, ..) = seed().await?;
    let music = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let artist = create!(Item { library_id: music.id, kind: "MusicArtist", name: "Abba", sort_name: "Abba", tags: Some(LazyJson::from(vec!["adult".into()])) }).await?;
    let album = create!(Item { library_id: music.id, parent_id: artist.id, kind: "MusicAlbum", name: "Gold", sort_name: "Gold" }).await?;
    let track = create!(Item { library_id: music.id, parent_id: album.id, kind: "Audio", name: "Waterloo", sort_name: "Waterloo" }).await?;
    let photos = create!(Library { name: "Photos", kind: "photos", paths: laravel::db::Json(vec!["/media/photos".into()]) }).await?;
    let trip = create!(Item { library_id: photos.id, kind: "PhotoAlbum", name: "Trip", sort_name: "Trip", tags: Some(LazyJson::from(vec!["adult".into()])) }).await?;
    let day = create!(Item { library_id: photos.id, parent_id: trip.id, kind: "PhotoAlbum", name: "Day 1", sort_name: "Day 1" }).await?;
    let photo = create!(Item { library_id: photos.id, parent_id: day.id, kind: "Photo", name: "Beach", sort_name: "Beach" }).await?;
    let chains = [artist.id, album.id, track.id, trip.id, day.id, photo.id];
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    for id in chains {
        app.get(format!("/items/{}", id.simple())).header("authorization", &auth).await.assert_not_found();
    }
    app.get(format!("/items/{}", movie.id.simple())).header("authorization", &auth).await.assert_ok();
    let policy = app::models::UserPolicy { allowed_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    for id in chains {
        app.get(format!("/items/{}", id.simple())).header("authorization", &auth).await.assert_ok();
    }
    app.get(format!("/items/{}", movie.id.simple())).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn tags_nobody_carries(app: Application) -> laravel::Result<()> {
    let (mut user, ..) = seed().await?;
    let policy = app::models::UserPolicy { blocked_tags: vec!["absent".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 4);
    let policy = app::models::UserPolicy { allowed_tags: vec!["absent".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 0);
    Ok(())
}

#[laravel::test]
async fn ratings_above_the_maximum_and_blocked_unrated_kinds_are_hidden(app: Application) -> laravel::Result<()> {
    let (mut user, _library, mut movie, mut series, episode) = seed().await?;
    laravel::model::update!(movie { official_rating: Some("PG-13".to_string()) }).await?;
    laravel::model::update!(series { official_rating: Some("TV-MA".to_string()) }).await?;
    let policy = app::models::UserPolicy { max_parental_rating: Some(13), ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.Id", movie.id.simple().to_string().as_str());
    app.get(format!("/items/{}", episode.id.simple())).header("authorization", &auth).await.assert_not_found();
    laravel::model::update!(movie { official_rating: None::<String> }).await?;
    let policy = app::models::UserPolicy { block_unrated_items: vec!["Movie".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    app.get("/items?recursive=true").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 3);
    app.get(format!("/items/{}", movie.id.simple())).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn collections_and_playlists_without_an_allowed_member_are_hidden(app: Application) -> laravel::Result<()> {
    let (mut user, _library, mut movie, _series, _episode) = seed().await?;
    laravel::model::update!(movie { official_rating: Some("TV-MA".to_string()) }).await?;
    let hidden = create!(Item { kind: "BoxSet", name: "Adults", sort_name: "Adults" }).await?;
    hidden.members().attach(vec![movie.id]).await?;
    let empty = create!(Item { kind: "BoxSet", name: "Empty", sort_name: "Empty" }).await?;
    let playlist = create!(Item { kind: "Playlist", name: "Mix", sort_name: "Mix", open_access: true }).await?;
    create!(app::models::PlaylistEntry { playlist_id: playlist.id, item_id: movie.id, position: 0 }).await?;
    Item::refresh_members(vec![hidden.id, playlist.id]).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get("/items?recursive=true&includeItemTypes=BoxSet,Playlist").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 3);
    let policy = app::models::UserPolicy { max_parental_rating: Some(13), ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    app.get("/items?recursive=true&includeItemTypes=BoxSet,Playlist").header("authorization", &auth).await.assert_ok()
        .assert_json_count_at("Items", 1)
        .assert_json_path("Items.0.Id", empty.id.simple().to_string().as_str());
    app.get(format!("/items/{}", hidden.id.simple())).header("authorization", &auth).await.assert_not_found();
    laravel::model::update!(movie { official_rating: Some("PG-13".to_string()) }).await?;
    app.get("/items?recursive=true&includeItemTypes=BoxSet,Playlist").header("authorization", &auth).await.assert_ok().assert_json_count_at("Items", 3);
    Ok(())
}

#[laravel::test]
async fn a_collection_shows_while_one_of_its_members_passes_the_rating(app: Application) -> laravel::Result<()> {
    let (mut user, library, mut movie, ..) = seed().await?;
    laravel::model::update!(movie { official_rating: Some("TV-MA".to_string()) }).await?;
    let plain = create!(Item { library_id: library.id, kind: "Movie", name: "Plain", sort_name: "Plain" }).await?;
    let policy = app::models::UserPolicy { max_parental_rating: Some(13), enable_all_folders: true, enable_collection_management: true, ..Default::default() };
    laravel::model::update!(user { is_admin: true, policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let set = app.post(format!("/Collections?name=Set&ids={}", movie.id.simple())).header("authorization", &auth).await.assert_ok().json()["Id"].as_str().unwrap().to_owned();
    app.get(format!("/items/{set}")).header("authorization", &auth).await.assert_not_found();
    app.post(format!("/Collections/{set}/Items?ids={}", plain.id.simple())).header("authorization", &auth).await.assert_no_content();
    app.get(format!("/items/{set}")).header("authorization", &auth).await.assert_ok();
    app.delete(format!("/Collections/{set}/Items?ids={}", plain.id.simple())).header("authorization", &auth).await.assert_no_content();
    app.get(format!("/items/{set}")).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_collection_hides_once_its_only_member_is_rated_above_the_maximum(app: Application) -> laravel::Result<()> {
    let (mut user, _library, mut movie, ..) = seed().await?;
    laravel::model::update!(movie { official_rating: Some("G".to_string()) }).await?;
    let set = create!(Item { kind: "BoxSet", name: "Kids", sort_name: "Kids" }).await?;
    set.members().attach(vec![movie.id]).await?;
    Item::refresh_members(vec![set.id]).await?;
    let policy = app::models::UserPolicy { max_parental_rating: Some(13), enable_all_folders: true, ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/items/{}", set.id.simple())).header("authorization", &auth).await.assert_ok();
    laravel::model::update!(movie { official_rating: Some("R".to_string()) }).await?;
    app.get(format!("/items/{}", set.id.simple())).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_empty_collection_shows_and_a_playlist_of_a_rated_member_does_not(app: Application) -> laravel::Result<()> {
    let (mut user, _library, mut movie, ..) = seed().await?;
    laravel::model::update!(movie { official_rating: Some("TV-MA".to_string()) }).await?;
    let empty = create!(Item { kind: "BoxSet", name: "Empty", sort_name: "Empty" }).await?;
    let playlist = create!(Item { kind: "Playlist", name: "Mix", sort_name: "Mix", open_access: true }).await?;
    create!(app::models::PlaylistEntry { playlist_id: playlist.id, item_id: movie.id, position: 0 }).await?;
    Item::refresh_members(vec![playlist.id]).await?;
    let policy = app::models::UserPolicy { max_parental_rating: Some(13), enable_all_folders: true, ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/items/{}", empty.id.simple())).header("authorization", &auth).await.assert_ok();
    app.get(format!("/items/{}", playlist.id.simple())).header("authorization", &auth).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_collection_is_not_hidden_by_the_blocked_tags_of_its_members(app: Application) -> laravel::Result<()> {
    let (mut user, _library, mut movie, ..) = seed().await?;
    laravel::model::update!(movie { tags: Some(LazyJson::from(vec!["adult".into()])) }).await?;
    let set = create!(Item { kind: "BoxSet", name: "Set", sort_name: "Set" }).await?;
    set.members().attach(vec![movie.id]).await?;
    Item::refresh_members(vec![set.id]).await?;
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], enable_all_folders: true, ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.get(format!("/items/{}", set.id.simple())).header("authorization", &auth).await.assert_ok();
    app.get(format!("/items/{}", movie.id.simple())).header("authorization", &auth).await.assert_not_found();
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], max_parental_rating: Some(13), enable_all_folders: true, ..Default::default() };
    laravel::model::update!(user { policy: Some(policy) }).await?;
    app.get(format!("/items/{}", set.id.simple())).header("authorization", &auth).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn items_filter_by_ancestor_and_episode_number(app: Application) -> laravel::Result<()> {
    let (user, library, _movie, series, _episode) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let base = format!("/items?recursive=true&include_item_types=Episode&ancestor_ids={}", series.id.simple());
    app.get(format!("{base}&parent_index_number=1&index_number=1")).header("authorization", &auth).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Good News");
    app.get(format!("{base}&index_number=2")).header("authorization", &auth).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    app.get(format!("/items?recursive=true&include_item_types=Episode&ancestor_ids={},{}&index_number=1", library.id.simple(), series.id.simple())).header("authorization", &auth).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    Ok(())
}

#[laravel::test]
async fn items_filter_by_type_and_parent_with_total(app: Application) -> laravel::Result<()> {
    let (user, library, _movie, series, _episode) = seed().await?;
    let token = token(&app, &user).await;
    app.get("/items?include_item_types=Movie&recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Heat");
    app.get(format!("/items?parent_id={}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Type", "Season");
    app.get(format!("/users/{}/items?parent_id={}", user.id.simple(), library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get(format!("/items?parent_id={}&recursive=true", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 4);
    // A full page counts the rest; a short page or one past the end still gives the whole total.
    for (page, items) in [("limit=2", 2), ("limit=10&startIndex=1", 3), ("startIndex=9", 0)] {
        app.get(format!("/items?parent_id={}&recursive=true&{page}", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
            .assert_json_path("TotalRecordCount", 4)
            .assert_json_count_at("Items", items);
    }
    app.get(format!("/items?parent_id={}&recursive=true", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get(format!("/items?parent_id={}&recursive=true&MediaTypes=Video&ExcludeItemTypes=Movie", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Type", "Episode");
    app.get("/user_items/resume?mediaTypes=Audio").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn an_item_by_id_carries_its_runtime_people_and_parents(app: Application) -> laravel::Result<()> {
    let (user, _library, movie, series, episode) = seed().await?;
    let (mann, pacino) = (create!(Person { name: "Michael Mann" }).await?, create!(Person { name: "Al Pacino" }).await?);
    movie.people().attach([(&mann, joined!(ItemPerson { kind: "Director" })), (&pacino, joined!(ItemPerson { kind: "Actor", role: "Hanna" }))]).await?;
    let token = token(&app, &user).await;
    app.get(format!("/items/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Type", "Movie")
        .assert_json_path("Id", movie.id.simple().to_string().as_str())
        .assert_json_path("RunTimeTicks", 5400_i64 * 10_000_000)
        .assert_json_path("People.0.Name", "Al Pacino")
        .assert_json_path("People.0.Role", "Hanna");
    app.get(format!("/items/{}", pacino.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Type", "Person")
        .assert_json_path("MovieCount", 1);
    app.get(format!("/items?PersonIds={}&Recursive=true", pacino.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Heat");
    app.get(format!("/items/{}", episode.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SeasonName", "Season 1")
        .assert_json_path("VideoType", "VideoFile");
    app.get(format!("/items/{}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("ChildCount", 1);
    Ok(())
}

#[laravel::test]
async fn latest_and_resume_list_the_user_items(app: Application) -> laravel::Result<()> {
    let (user, library, _, _, episode) = seed().await?;
    create!(UserItem { user_id: user.id, item_id: episode.id, position_ms: 60_000, played: true }).await?;
    let token = token(&app, &user).await;
    let latest = app.get(format!("/items/latest?parent_id={}", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    latest.assert_ok();
    // HidePlayedInLatest, on by default, leaves the played episode out.
    assert_eq!(latest.json().as_array().map(Vec::len), Some(1));
    for name in ["Half Loop", "Defiant Jazz"] {
        create!(Item { library_id: library.id, parent_id: episode.parent_id, series_id: episode.series_id, kind: "Episode", name: name, sort_name: name }).await?;
    }
    // A movies library lists Movie by default, as Jellyfin: the episodes are asked for.
    let grouped = app.get("/items/latest?includeItemTypes=Movie,Episode").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.json();
    let kinds: Vec<(&str, u64)> = grouped.as_array().unwrap().iter().map(|i| (i["Type"].as_str().unwrap(), i["ChildCount"].as_u64().unwrap_or(0))).collect();
    assert!(kinds.len() == 2 && kinds.contains(&("Series", 2)), "{kinds:?}");
    let flat = app.get("/items/latest?GroupItems=false&includeItemTypes=Movie,Episode").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.json();
    assert_eq!(flat.as_array().map(Vec::len), Some(3));
    // The show is finished: its episode leaves Resume, the movie stays.
    SeriesProgress::rebuild().await?;
    app.get("/user_items/resume").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    Ok(())
}

#[laravel::test]
async fn resume_follows_user_id_for_an_admin_only(app: Application) -> laravel::Result<()> {
    let (user, _, movie, ..) = seed().await?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    create!(UserItem { user_id: admin.id, item_id: movie.id, position_ms: 120_000 }).await?;
    let other = User::factory().create().await?;
    let (token, admin_token) = (token(&app, &user).await, token(&app, &admin).await);
    let for_other = format!("/user_items/resume?userId={}", other.id.simple());
    app.get("/user_items/resume").header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.get(&for_other).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    app.get(&for_other).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(403);
    Ok(())
}

#[laravel::test]
async fn a_list_carries_only_the_fields_asked_for(app: Application) -> laravel::Result<()> {
    let (user, library, ..) = seed().await?;
    let alien = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien", overview: "A crew wakes up." }).await?;
    let token = token(&app, &user).await;
    let films = format!("/items?parent_id={}&include_item_types=Movie", library.id.simple());
    app.get(&films).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Name", "Alien")
        .assert_json_missing_path("Items.0.Overview")
        .assert_json_missing_path("Items.0.DateCreated")
        .assert_json_missing_path("Items.0.CanDelete")
        .assert_json_missing_path("Items.0.SeriesName")
        .assert_json_path("Items.0.ChannelId", serde_json::Value::Null)
        .assert_json_path("Items.0.ImageTags", serde_json::json!({}));
    app.get(format!("{films}&Fields=Overview,Genres")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.Overview", "A crew wakes up.")
        .assert_json_count_at("Items.0.Genres", 0);
    app.get(format!("{films}&EnableImages=false")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_missing_path("Items.0.ImageTags");
    app.get(format!("{films}&EnableUserData=false")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_missing_path("Items.0.UserData")
        .assert_json_path("Items.0.Name", "Alien");
    app.get(format!("/items/{}", alien.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Overview", "A crew wakes up.")
        .assert_json_count_at("People", 0)
        .assert_json_path("DateCreated", alien.created_at.strftime("%Y-%m-%dT%H:%M:%S%.7fZ").to_string());
    Ok(())
}

#[laravel::test]
async fn a_root_listing_shows_the_libraries_and_the_playlists_folder(app: Application) -> laravel::Result<()> {
    let (user, ..) = seed().await?;
    create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let token = token(&app, &user).await;
    app.get("/Items").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_count_at("Items", 3)
        .assert_json_path("TotalRecordCount", 3)
        .assert_json_path("Items.0.CollectionType", "movies")
        .assert_json_path("Items.1.CollectionType", "tvshows")
        .assert_json_path("Items.2.Type", "ManualPlaylistsFolder")
        .assert_json_path("Items.2.Id", "1071671e7bffa0532e930debee501d2e")
        .assert_json_path("Items.2.CollectionType", "playlists");
    app.post("/playlists").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).json(serde_json::json!({ "Name": "Friday" })).await;
    let folder = app.get("/Items").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.json()["Items"][2]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items?ParentId={folder}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Type", "Playlist");
    // The web client's list page reads the folder itself.
    app.get(format!("/Items/{folder}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Type", "ManualPlaylistsFolder")
        .assert_json_path("ChildCount", 1)
        .assert_json_path("MediaType", "Unknown");
    Ok(())
}

#[laravel::test]
async fn latest_in_a_tv_library_shows_a_season_a_series_or_an_episode_as_jellyfin(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let tv = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/tv".into()]) }).await?;
    let mut old = Vec::new();
    // Lost: two new episodes of its second season; Dark: two new ones of its only season; Fargo: one new, one old.
    for (name, seasons, new) in [("Lost", 2, 2), ("Dark", 1, 2), ("Fargo", 1, 1)] {
        let series = create!(Item { library_id: tv.id, kind: "Series", name: name, sort_name: name }).await?;
        for n in 1..=seasons {
            let season = create!(Item { library_id: tv.id, parent_id: series.id, series_id: series.id, kind: "Season", name: format!("Season {n}"), sort_name: format!("Season {n}"), index_number: n }).await?;
            let count = if n < seasons { 1 } else if new == 1 { 2 } else { new };
            for e in 1..=count {
                let episode = create!(Item { library_id: tv.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: format!("{name} {n}x{e}"), sort_name: format!("{e}"), index_number: e, parent_index_number: n }).await?;
                if n < seasons || (new == 1 && e == 1) {
                    old.push(episode.id);
                }
            }
        }
    }
    let days_ago = laravel::time::Timestamp::from_second(laravel::time::Timestamp::now().as_second() - 3 * 86_400).unwrap();
    laravel::db::table("items").filter(laravel::db::col("id").is_in(old)).update(laravel::db::values! { created_at: days_ago }).await?;
    let token = token(&app, &user).await;
    for url in [format!("/items/latest?parent_id={}", tv.id.simple()), "/items/latest".to_owned()] {
        let latest = app.get(url).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.json();
        let mut shown: Vec<(String, String)> = latest.as_array().unwrap().iter().map(|i| (i["Type"].as_str().unwrap().to_owned(), i["Name"].as_str().unwrap().to_owned())).collect();
        shown.sort();
        assert_eq!(shown, [("Episode", "Fargo 1x2"), ("Season", "Season 2"), ("Series", "Dark")].map(|(k, n)| (k.to_owned(), n.to_owned())));
    }
    Ok(())
}

#[laravel::test]
async fn items_sort_by_every_field_given(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let music = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["/media/music".into()]) }).await?;
    let zulu = create!(Item { library_id: music.id, kind: "MusicAlbum", name: "Zulu", sort_name: "zulu", year: 2001, album_artist_list: Some(LazyJson::from(vec!["Abba".to_owned()])) }).await?;
    let alpha = create!(Item { library_id: music.id, kind: "MusicAlbum", name: "Alpha", sort_name: "alpha", year: 2001, album_artist_list: Some(LazyJson::from(vec!["Muse".to_owned()])) }).await?;
    for (album, name, sort) in [(&zulu, "Un", "0001 - un"), (&alpha, "Deux", "0002 - deux"), (&alpha, "Trois", "0001 - trois")] {
        create!(Item { library_id: music.id, parent_id: album.id, kind: "Audio", name: name, sort_name: sort }).await?;
    }
    let names = |url: &'static str| {
        let app = &app;
        let token = token.clone();
        async move {
            let body = app.get(url).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json();
            body["Items"].as_array().unwrap().iter().map(|i| i["Name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        }
    };
    assert_eq!(names("/Items?Recursive=true&IncludeItemTypes=Audio&SortBy=Album,SortName").await, ["Trois", "Deux", "Un"]);
    assert_eq!(names("/Items?Recursive=true&IncludeItemTypes=MusicAlbum&SortBy=AlbumArtist,SortName").await, ["Zulu", "Alpha"]);
    assert_eq!(names("/Items?Recursive=true&IncludeItemTypes=MusicAlbum&SortBy=ProductionYear,SortName&SortOrder=Ascending,Descending").await, ["Zulu", "Alpha"]);
    let mut alpha = alpha;
    laravel::model::update!(alpha { year: 1999 }).await?;
    assert_eq!(names("/Items?Recursive=true&IncludeItemTypes=MusicAlbum&SortBy=PremiereDate,SortName").await, ["Alpha", "Zulu"]);
    Ok(())
}

#[laravel::test]
async fn runtime_sorts_by_exact_ticks(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Zed", sort_name: "Zed", runtime_seconds: 90, duration_ticks: 900_000_000i64 }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Abe", sort_name: "Abe", runtime_seconds: 90, duration_ticks: 900_230_000i64 }).await?;
    let token = token(&app, &user).await;
    let list = app.get("/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=Runtime&SortOrder=Descending").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.json();
    assert_eq!(list["Items"][0]["Name"], "Abe", "{list}");
    Ok(())
}

fn stream_media(streams: serde_json::Value) -> Stored {
    serde_json::from_value(serde_json::json!({ "container": "mkv", "streams": streams })).unwrap()
}

#[laravel::test]
async fn an_episode_track_reaches_its_season_and_series_until_it_goes(app: Application) -> laravel::Result<()> {
    let (user, _, _, series, mut episode) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    episode.save_media(stream_media(serde_json::json!([{ "index": 0, "type": "Audio", "language": "jpn" }]))).await?;
    app.get("/Items?AudioLanguages=jpn&IncludeItemTypes=Series&Recursive=true").header("authorization", &auth).await.assert_json_count_at("Items", 1);
    app.get("/Items?AudioLanguages=jpn&IncludeItemTypes=Season&Recursive=true").header("authorization", &auth).await.assert_json_count_at("Items", 1);
    episode.save_media(stream_media(serde_json::json!([{ "index": 0, "type": "Audio", "language": "eng" }]))).await?;
    app.get("/Items?AudioLanguages=jpn&IncludeItemTypes=Series&Recursive=true").header("authorization", &auth).await.assert_json_count_at("Items", 0);
    Item::destroy(vec![episode.id]).await?;
    app.get("/Items?AudioLanguages=eng&IncludeItemTypes=Series&Recursive=true").header("authorization", &auth).await.assert_json_count_at("Items", 0);
    assert!(Item::find(series.id).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn an_alternate_version_track_counts_for_its_primary(app: Application) -> laravel::Result<()> {
    let (user, library, mut movie, _, _) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    let mut version = create!(Item { library_id: library.id, primary_version_id: Some(movie.id), kind: "Movie", name: "Heat (ger)", sort_name: "Heat" }).await?;
    version.save_media(stream_media(serde_json::json!([{ "index": 0, "type": "Audio", "language": "ger" }]))).await?;
    movie.save_media(stream_media(serde_json::json!([{ "index": 0, "type": "Subtitle" }]))).await?;
    app.get("/Items?AudioLanguages=ger&IncludeItemTypes=Movie").header("authorization", &auth).await.assert_json_count_at("Items", 1);
    app.get("/Items?SubtitleLanguages=und&IncludeItemTypes=Movie").header("authorization", &auth).await.assert_json_count_at("Items", 1);
    Ok(())
}

#[laravel::test]
async fn a_moved_episode_takes_its_tracks_to_its_new_series(app: Application) -> laravel::Result<()> {
    let (user, library, _, series, mut episode) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    episode.save_media(stream_media(serde_json::json!([{ "index": 0, "type": "Audio", "language": "jpn" }]))).await?;
    let other = create!(Item { library_id: library.id, kind: "Series", name: "Other", sort_name: "Other" }).await?;
    laravel::model::update!(episode { parent_id: Some(other.id), series_id: Some(other.id) }).await?;
    let found = app.get("/Items?AudioLanguages=jpn&IncludeItemTypes=Series&Recursive=true").header("authorization", &auth).await;
    found.assert_json_count_at("Items", 1);
    assert_eq!(found.json()["Items"][0]["Id"].as_str(), Some(other.id.simple().to_string().as_str()), "{}", series.id);
    Ok(())
}

fn media_app() -> Application {
    let root = std::env::temp_dir().join(format!("child-counts-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("movies")).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = media_app)]
async fn child_counts_of_the_libraries_follow_a_new_library(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let token = token(&app, &admin).await;
    let films_children = || async { app.get("/UserViews").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json()["Items"].as_array().unwrap().iter().find(|v| v["Name"] == "Films").unwrap()["ChildCount"].as_u64() };
    assert_eq!(films_children().await, Some(1));
    create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien" }).await?;
    // Until a library changes or a scan ends, the count is the one read a minute ago.
    app.post("/Library/VirtualFolders?name=Clips&collectionType=movies&refreshLibrary=false").header("authorization", format!("MediaBrowser Token=\"{token}\"")).json(serde_json::json!({ "LibraryOptions": { "PathInfos": [{ "Path": "/media/movies" }] } })).await.assert_no_content();
    assert_eq!(films_children().await, Some(2));
    Ok(())
}

async fn total(app: &Application, auth: &str, query: &str) -> u64 {
    app.get(format!("/items?recursive=true&{query}")).header("authorization", auth).await.assert_ok().json()["TotalRecordCount"].as_u64().unwrap()
}

#[laravel::test]
async fn likes_favorites_and_locations_filter_as_jellyfin(app: Application) -> laravel::Result<()> {
    let (user, _, movie, series, _) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    app.post(format!("/UserFavoriteItems/{}", movie.id.simple())).header("authorization", &auth).await.assert_ok();
    app.post(format!("/UserItems/{}/Rating?likes=true", series.id.simple())).header("authorization", &auth).await.assert_ok();
    let all = total(&app, &auth, "").await;
    assert!(all > 2);
    assert_eq!(total(&app, &auth, "filters=Likes").await, 1);
    assert_eq!(total(&app, &auth, "filters=IsFavoriteOrLikes").await, 2);
    assert_eq!(total(&app, &auth, "filters=IsFavorite").await, 1);
    assert_eq!(total(&app, &auth, "isMissing=true").await, 0);
    assert_eq!(total(&app, &auth, "isMissing=false").await, all);
    assert_eq!(total(&app, &auth, "locationTypes=Virtual").await, 0);
    assert_eq!(total(&app, &auth, "locationTypes=Virtual,FileSystem").await, 0);
    assert_eq!(total(&app, &auth, "locationTypes=Remote").await, all);
    assert_eq!(total(&app, &auth, "locationTypes=FileSystem").await, all);
    Ok(())
}

#[laravel::test]
async fn resolution_filters_follow_jellyfin(app: Application) -> laravel::Result<()> {
    let (user, library, ..) = seed().await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &user).await);
    create!(Item { library_id: library.id, kind: "Movie", name: "Sd", sort_name: "Sd", width: Some(720), height: Some(480) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Hd", sort_name: "Hd", width: Some(1920), height: Some(1080) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Uhd", sort_name: "Uhd", width: Some(3840), height: Some(2160) }).await?;
    let versioned = create!(Item { library_id: library.id, kind: "Movie", name: "Versioned", sort_name: "Versioned", width: Some(720), height: Some(480) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Versioned 4K", sort_name: "Versioned", width: Some(3840), height: Some(2160), primary_version_id: Some(versioned.id) }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Dark", sort_name: "Dark" }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: "Pilot", sort_name: "Pilot", index_number: 1, parent_index_number: 1, width: Some(1920), height: Some(1080) }).await?;
    assert_eq!(total(&app, &auth, "isHd=false").await, 1);
    assert_eq!(total(&app, &auth, "isHd=true").await, 4);
    assert_eq!(total(&app, &auth, "is4K=true").await, 2);
    assert_eq!(total(&app, &auth, "isHd=true&is4K=true").await, 6);
    assert_eq!(total(&app, &auth, "minWidth=1900").await, 4);
    assert_eq!(total(&app, &auth, "maxWidth=1000").await, 1);
    assert_eq!(total(&app, &auth, "isHd=true&includeItemTypes=Series").await, 1);
    assert_eq!(total(&app, &auth, "is4K=false").await, 0);
    Ok(())
}
