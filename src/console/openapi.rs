use laravel::Application;
use laravel::console::{Console, command};

/// Print the OpenAPI document of the routes whose handlers are wrapped in `api`.
#[command("route:openapi")]
async fn route_openapi(
    #[arg(long, default_value = "1.0.0", help = "The document's version, in its `info` object.")]
    api_version: String,
    app: &Application,
    console: &mut Console,
) -> laravel::Result<u8> {
    console.line(serde_json::to_string_pretty(&larafin_openapi::spec(app, api_version))?);
    Ok(0)
}
