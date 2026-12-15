use app::models::{Item, Library, User, UserPolicy};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn an_admin_groups_movies_into_a_collection(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true, policy: Some(UserPolicy { enable_collection_management: true, ..Default::default() }) }).await?;
    let viewer = User::factory().create().await?;
    let library = create!(Library { name: "Collections", kind: "boxsets", paths: laravel::db::Json(vec![]) }).await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec![]) }).await?;
    let heat = create!(Item { library_id: films.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let (admin_token, viewer_token) = (token(&app, &admin).await, token(&app, &viewer).await);
    let ids = format!("{},{}", heat.id.simple(), thief.id.simple());

    app.post(format!("/collections?name=Mann&ids={ids}")).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer_token)).await.assert_forbidden();
    let created = app.post(format!("/collections?name=Mann&ids={ids}")).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await;
    let set = created.json()["Id"].as_str().unwrap().to_owned();
    app.get(format!("/items?parent_id={}&Fields=ChildCount", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer_token)).await
        .assert_json_path("Items.0.Name", "Mann")
        .assert_json_path("Items.0.ChildCount", 2);
    app.get(format!("/items?parent_id={}&recursive=true&include_item_types=BoxSet", films.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer_token)).await
        .assert_json_path("TotalRecordCount", 1);
    app.delete(format!("/collections/{set}/items?ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_no_content();
    app.get(format!("/items?parent_id={set}")).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer_token)).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Name", "Thief");
    Ok(())
}

#[laravel::test]
async fn a_new_collection_gets_a_collections_view(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true, policy: Some(UserPolicy { enable_collection_management: true, ..Default::default() }) }).await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let admin_token = token(&app, &admin).await;

    app.post(format!("/collections?name=Mann&ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_ok();
    let views = app.get("/user_views").header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.json();
    let view = views["Items"].as_array().unwrap().iter().find(|v| v["CollectionType"] == "boxsets").unwrap();
    let id = view["Id"].as_str().unwrap().to_owned();
    app.get(format!("/items?parent_id={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await
        .assert_json_path("Items.0.Name", "Mann");
    Ok(())
}

#[laravel::test]
async fn only_an_admin_manages_collections(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true, policy: Some(UserPolicy { enable_collection_management: true, ..Default::default() }) }).await?;
    let viewer = User::factory().create().await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let (admin_token, viewer_token) = (token(&app, &admin).await, token(&app, &viewer).await);

    app.post(format!("/collections?name=Mann&ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer_token)).await.assert_forbidden();
    app.post(format!("/collections?name=Mann&ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn an_admin_without_the_collection_flag_is_refused(app: Application) -> laravel::Result<()> {
    let mut admin = User::factory().create().await?;
    update!(admin { is_admin: true }).await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let admin_token = token(&app, &admin).await;

    app.post(format!("/collections?name=Mann&ids={}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", admin_token)).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn a_user_with_the_flag_manages_collections_and_locks_them(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    update!(user { policy: Some(UserPolicy { enable_collection_management: true, ..Default::default() }) }).await?;
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let thief = create!(Item { kind: "Movie", name: "Thief", sort_name: "Thief" }).await?;
    let token = token(&app, &user).await;

    app.post(format!("/collections?name=Mann&ids={}&isLocked=true", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok();
    let set = Item::first_where(Item::kind.eq("BoxSet")).await?.unwrap();
    assert!(set.lock_data);
    app.delete(format!("/collections/{}/items", set.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_bad_request();
    app.post(format!("/collections/{}/items", set.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_bad_request();
    app.post(format!("/collections/{}/items?ids={}", set.id.simple(), thief.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    Ok(())
}
