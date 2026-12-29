//! Jellyfin's HTTP API, signed in with the export key.

use laravel::http::client::{PendingRequest, Response};

pub(crate) struct Jellyfin {
    pub(crate) server: String,
    pub(crate) key: String,
}

impl Jellyfin {
    pub(crate) fn at(&self, request: PendingRequest) -> PendingRequest {
        request.header("Authorization", format!("MediaBrowser Token=\"{}\"", self.key))
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.server.trim_end_matches('/'))
    }

    pub(crate) async fn send(&self, request: PendingRequest, what: &str) -> laravel::Result<Response> {
        let response = self.at(request).await?;
        if !response.successful() {
            let detail: String = response.text().chars().take(500).collect();
            return Err(laravel::Error::msg(format!("Jellyfin refused {what}: HTTP {} {detail}", response.status())));
        }
        Ok(response)
    }
}
