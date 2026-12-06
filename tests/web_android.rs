use app::models::User;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_login_page_asks_for_the_shell_bundle_the_android_app_looks_for(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    app.get("/web/login").await.assert_ok().assert_see("main.shell.bundle.js");
    app.get("/main.shell.bundle.js").await.assert_ok();
    Ok(())
}
