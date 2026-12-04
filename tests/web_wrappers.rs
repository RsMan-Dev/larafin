use laravel::http::Method;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_webos_app_reads_a_string_start_url_from_the_manifest(app: Application) -> laravel::Result<()> {
    let manifest = app.get("/web/manifest.json").await.assert_ok().json();
    assert!(manifest["start_url"].is_string());
    Ok(())
}

#[laravel::test]
async fn the_webos_start_page_with_a_trailing_slash_reaches_the_web_app(app: Application) -> laravel::Result<()> {
    let page = app.get("/web/").follow_redirects().await;
    page.assert_ok().assert_see("main.shell.bundle.js");
    Ok(())
}

#[laravel::test]
async fn head_requests_answer_like_get_without_a_body(app: Application) -> laravel::Result<()> {
    app.request(Method::HEAD, "/").await.assert_redirect_to("/web");
    let web = app.request(Method::HEAD, "/web").await;
    assert!(web.status().is_redirection() || web.status().is_success());
    assert!(web.text().is_empty());
    Ok(())
}
