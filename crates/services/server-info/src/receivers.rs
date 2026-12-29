//! The Jellyfin client receivers (Chromecast builds) the server lists.

use serde::Serialize;

#[derive(Serialize, Clone, Copy, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Receiver {
    pub id: &'static str,
    name: &'static str,
}

pub const RECEIVERS: [Receiver; 2] = [Receiver { id: "F007D354", name: "Stable" }, Receiver { id: "6F511C87", name: "Unstable" }];
