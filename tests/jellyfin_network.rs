//! Server-wide guards from the dashboard: remote access, the remote IP filter, local networks, Quick Connect and
//! client logs. One test, since these settings hold for every request.

use crate::session::signed_in;
use larafin_db::{User, UserPolicy};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

const REMOTE: [u8; 4] = [203, 0, 113, 7];
const AUTH: &str = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;

#[laravel::test]
async fn the_dashboard_network_settings_hold(app: Application) -> laravel::Result<()> {
    // The settings live on the local disk, which parallel tests share unless faked.
    let _local = laravel::storage::fake("local")?;
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("system", &json!({})).await?;
    let mut user = User::factory().create().await?;
    let token = signed_in(&user).await;
    let bearer = format!("MediaBrowser Token=\"{token}\"");

    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({ "EnableRemoteAccess": false })).await?;
    app.get("/System/Info/Public").with_ip(REMOTE).await.assert_forbidden();
    app.get("/System/Info/Public").await.assert_ok().assert_header("x-content-type-options", "nosniff");
    // A local network named in the dashboard is not remote.
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({ "EnableRemoteAccess": false, "LocalNetworkSubnets": ["203.0.113.7/32"] })).await?;
    app.get("/System/Info/Public").with_ip(REMOTE).await.assert_ok();
    with_remote_off(&mut user).await?;
    app.get("/Users/Me").with_ip(REMOTE).header("authorization", bearer.as_str()).await.assert_ok();

    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({ "RemoteIPFilter": ["8.8.8.0/24"] })).await?;
    app.get("/System/Info/Public").with_ip(REMOTE).await.assert_forbidden();
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({ "RemoteIPFilter": ["203.0.113.7/32"] })).await?;
    app.get("/System/Info/Public").with_ip(REMOTE).await.assert_ok();
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({ "RemoteIPFilter": ["203.0.113.7/32"], "IsRemoteIPFilterBlacklist": true })).await?;
    app.get("/System/Info/Public").with_ip(REMOTE).await.assert_forbidden();
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("network", &json!({ "LocalNetworkSubnets": ["203.0.113.7/32"] })).await?;

    app.post("/QuickConnect/Initiate").header("authorization", AUTH).await.assert_ok();
    app.post("/ClientLog/Document").header("authorization", bearer.as_str()).header("content-type", "text/plain").body("hello").await.assert_ok();
    app.post("/ClientLog/Document").header("authorization", bearer.as_str()).header("content-type", "text/plain").body("x".repeat(1_000_001)).await.assert_status(413);
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("system", &json!({ "QuickConnectAvailable": false, "AllowClientLogUpload": false })).await?;
    app.get("/QuickConnect/Enabled").await.assert_ok().assert_json(json!(false));
    app.post("/QuickConnect/Initiate").header("authorization", AUTH).await.assert_unauthorized();
    app.post("/ClientLog/Document").header("authorization", bearer.as_str()).header("content-type", "text/plain").body("hello").await.assert_forbidden();
    Ok(())
}

async fn with_remote_off(user: &mut User) -> laravel::Result<()> {
    update!(user { policy: Some(UserPolicy { enable_remote_access: false, ..Default::default() }) }).await
}
