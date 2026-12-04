use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_non_admin_is_forbidden(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/web/admin").acting_as(&user).await.assert_forbidden();
    app.get("/web/admin/users").acting_as(&user).await.assert_forbidden();
    app.get(format!("/web/admin/users/{}", user.id.simple())).acting_as(&user).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn an_admin_opens_each_dashboard_page(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    app.get("/web/admin").acting_as(&admin).await.assert_inertia().component("Admin/Dashboard");
    app.get("/web/admin/tasks").acting_as(&admin).await.assert_inertia().component("Admin/Tasks").equals("section", "tasks");
    app.get("/web/admin/users/new").acting_as(&admin).await.assert_inertia().component("Admin/User").equals("id", "new");
    app.get("/web/admin/nope").acting_as(&admin).await.assert_not_found();
    Ok(())
}
