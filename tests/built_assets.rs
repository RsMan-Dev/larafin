use laravel::testing::prelude::*;

#[laravel::test]
async fn built_assets_are_cached_for_good_and_served_precompressed(app: Application) -> laravel::Result<()> {
    let dir = laravel::config().app.public_path("build/assets");
    std::fs::create_dir_all(&dir)?;
    let name = format!("test-{}.js", std::process::id());
    std::fs::write(dir.join(&name), "plain")?;
    std::fs::write(dir.join(format!("{name}.br")), "brotli")?;
    let path = format!("/build/assets/{name}");

    let compressed = app.get(&path).header("accept-encoding", "br, gzip").await;
    let plain = app.get(&path).await;
    let missing = app.get("/build/assets/missing-0000.js").await;
    std::fs::remove_file(dir.join(&name))?;
    std::fs::remove_file(dir.join(format!("{name}.br")))?;

    compressed
        .assert_ok()
        .assert_header("cache-control", "public, max-age=31536000, immutable")
        .assert_header("content-encoding", "br")
        .assert_see("brotli");
    plain.assert_ok().assert_see("plain");
    missing.assert_status(404).assert_header_missing("cache-control");
    Ok(())
}
