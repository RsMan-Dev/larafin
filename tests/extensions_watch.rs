use std::sync::Arc;
use std::time::Duration;

use larafin_extensions as extensions;
use laravel::testing::prelude::*;

fn watched_app() -> Application {
    let root = std::env::temp_dir().join(format!("extensions-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("hello")).unwrap();
    std::fs::write(root.join("hello/extension.json"), r#"{ "id": "hello", "name": "Hello", "version": "1.0.0", "api": 1 }"#).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extensions/hello.wasm"), root.join("hello/server.wasm")).unwrap();
    app::testing::configure().with_envs([("EXTENSIONS_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = watched_app)]
async fn an_idle_extension_is_not_reloaded_but_an_edited_one_is(_app: Application) -> laravel::Result<()> {
    let _turn = crate::EXTENSIONS.lock().await;
    extensions::unload_all().await;
    extensions::start().await?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let loaded = extensions::get("hello").expect("loaded");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(Arc::ptr_eq(&loaded, &extensions::get("hello").unwrap()), "reading its own files reloaded it");

    std::fs::write(extensions::dir().join("hello/client.js"), "export default () => {}").unwrap();
    // a loaded CI machine compiles the component again slowly: wait for the reload, not a fixed delay
    let reloaded = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let now = extensions::get("hello").unwrap();
            if !Arc::ptr_eq(&loaded, &now) && now.client {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    assert!(reloaded.await.is_ok(), "an edit is picked up");
    Ok(())
}
