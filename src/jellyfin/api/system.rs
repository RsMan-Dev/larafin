use laravel::config::Section;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::VERSION;

pub async fn public_info(server: Section<Server>) -> Json<Value> {
    Json(json!({
        "LocalAddress": laravel::config().app.url,
        "ServerName": server.name,
        "Version": VERSION,
        "ProductName": "Jellyfin Server",
        "OperatingSystem": "",
        "Id": server.id,
        "StartupWizardCompleted": true,
    }))
}
