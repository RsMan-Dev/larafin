use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use larafin_db::AdminPolicy;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let lang = larafin_extensions::wanted_language(request.cookie("larafin-language").as_deref(), request.header("accept-language").and_then(larafin_item_resources::accepted));
        Ok(props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            is_admin => request.can(AdminPolicy::manage, ()).await?,
            api => larafin_accounts::of(request).await?,
            theme => laravel::resolve::<larafin_preferences::Preferences>().await?.web_theme().await?,
            extensions => larafin_extensions::clients(lang.as_deref()).await?,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
