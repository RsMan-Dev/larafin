//! A user as Jellyfin's JSON writes it. Here rather than in an API crate: the sign-in answers with one too.


use larafin_db::{Image, User, UserConfiguration, UserPolicy, policy};
use larafin_scoped::Scope;

/// What a user's JSON needs from the request: the server's id.
#[derive(Default)]
pub struct UserView {
    pub server_id: String,
}

impl UserView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[larafin_macros::serialize_extension(view = UserView, model = User, rename_all = "PascalCase", clone)]
impl UserResource {
    #[append]
    fn server_id(&self, view: &UserView) -> String {
        view.server_id.clone()
    }

    #[append]
    fn has_password(&self) -> bool {
        true
    }

    #[append]
    fn has_configured_password(&self) -> bool {
        true
    }

    #[append(null)]
    fn last_login_date(&self) -> Option<String> {
        self.last_login_at.map(|t| t.to_string())
    }

    #[append(null)]
    fn last_activity_date(&self) -> Option<String> {
        self.last_activity_at.map(|t| t.to_string())
    }

    #[append(rename = "Configuration")]
    fn json_configuration(&self) -> UserConfiguration {
        self.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default()
    }

    #[append(rename = "Policy")]
    fn json_policy(&self) -> UserPolicy {
        policy(self)
    }

    #[append]
    fn enable_auto_login(&self) -> bool {
        false
    }

    #[append]
    fn has_configured_easy_password(&self) -> bool {
        false
    }

    #[append]
    fn primary_image_tag(&self) -> Option<String> {
        self.image.as_ref().map(|i| Image::cache_tag(i.value()))
    }
}
