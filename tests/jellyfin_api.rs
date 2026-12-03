use laravel::testing::prelude::*;

#[laravel::test]
async fn any_casing_reaches_the_snake_case_route(app: Application) {
    app.get("/System/Info/Public").await.assert_ok().assert_json_path("ProductName", "Jellyfin Server");
    app.get("/system/info/public").await.assert_ok();
}
