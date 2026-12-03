use app::models::{Item, Library, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_non_admin_is_forbidden(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/web/admin").acting_as(&user).await.assert_forbidden();
    app.post("/web/admin/users").acting_as(&user).form([("name", "intrus"), ("password", "secret")]).await.assert_forbidden();
    assert_eq!(User::query().filter(User::name.eq("intrus")).count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn an_admin_creates_and_deletes_a_user_and_creates_a_library(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    app.post("/web/admin/users").acting_as(&admin).form([("name", "bob"), ("password", "secret")]).await.assert_redirect_to("/web/admin");
    let bob = User::first_where(User::name.eq("bob")).await?.expect("bob is created");

    app.post("/web/admin/libraries").acting_as(&admin).form([("name", "Films"), ("kind", "movies"), ("path", "movies")]).await.assert_redirect_to("/web/admin");
    let library = Library::first_where(Library::name.eq("Films")).await?.expect("library is created");
    assert_eq!(library.paths, serde_json::json!(["movies"]));

    app.post(format!("/web/admin/users/{}/delete", bob.id)).acting_as(&admin).await.assert_redirect_to("/web/admin");
    assert_eq!(User::query().filter(User::id.eq(bob.id)).count().await?, 0);

    create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien" }).await?;
    app.post(format!("/web/admin/libraries/{}/delete", library.id)).acting_as(&admin).await.assert_redirect_to("/web/admin");
    assert_eq!(Item::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn an_admin_cannot_remove_their_own_access(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    app.post(format!("/web/admin/users/{}/delete", admin.id)).acting_as(&admin).await;
    app.post(format!("/web/admin/users/{}", admin.id)).acting_as(&admin).form([("password", "")]).await;
    let admin = User::find_or_fail(admin.id).await?;
    assert!(admin.is_admin);
    app.post("/web/login").form([("name", "root"), ("password", "password")]).await.assert_redirect_to("/web");
    Ok(())
}
