use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::policies::AdminPolicy;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let lang = crate::extensions::wanted_language(request.cookie("larafin-language").as_deref(), request.header("accept-language").and_then(crate::jellyfin::resources::accepted));
        Ok(props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            is_admin => request.can(AdminPolicy::manage, ()).await?,
            api => super::api_token::of(request).await?,
            theme => crate::jellyfin::api::dashboard::web_theme().await?,
            extensions => crate::extensions::clients(lang.as_deref()).await?,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
