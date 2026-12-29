//! The public information of the server, as `/System/Info/Public` shows it to anyone.

use serde::Serialize;

use crate::version::VERSION;
use larafin_settings::{Server, server_id};

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PublicInfo {
    pub local_address: String,
    pub server_name: String,
    version: &'static str,
    product_name: &'static str,
    operating_system: &'static str,
    pub id: String,
    startup_wizard_completed: bool,
}

pub fn public_info_of(server: &Server, startup_wizard_completed: bool) -> PublicInfo {
    PublicInfo {
        local_address: laravel::config().app.url.clone(),
        server_name: server.name.clone(),
        version: VERSION,
        product_name: "Jellyfin Server",
        operating_system: "",
        id: server_id().to_owned(),
        startup_wizard_completed,
    }
}
