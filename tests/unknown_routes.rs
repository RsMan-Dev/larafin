use laravel::testing::prelude::*;

/// Jellyfin answers an unknown route with an empty 404, whatever the method.
#[laravel::test]
async fn unknown_routes_are_empty_404s(app: Application) -> laravel::Result<()> {
    for response in [app.get("/Nowhere/Items").await, app.post("/Nowhere/Items").await, app.delete("/Nowhere").await] {
        response.assert_status(404);
        assert_eq!(response.text(), "");
    }
    Ok(())
}
