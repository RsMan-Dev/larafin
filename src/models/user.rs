use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Image, UserConfiguration, UserPolicy};

#[larafin_macros::extend_serialize]
#[model]
#[derive(Authenticatable)]
#[serde(rename_all = "PascalCase")]
pub struct User {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub id: Uuid,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    #[serde(skip_serializing)]
    pub is_admin: bool,
    #[default]
    #[serde(skip_serializing)]
    pub is_disabled: bool,
    #[serde(skip_serializing)]
    pub policy: Option<UserPolicy>,
    #[serde(skip_serializing)]
    pub configuration: Option<UserConfiguration>,
    #[serde(skip_serializing)]
    pub image: Option<Image>,
    #[serde(skip_serializing)]
    pub last_login_at: Option<Timestamp>,
    #[serde(skip_serializing)]
    pub last_activity_at: Option<Timestamp>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[serde(skip_serializing)]
    pub created_at: Timestamp,
    #[serde(skip_serializing)]
    pub updated_at: Timestamp,
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.unique().name(),
            password: "password",
        })
    }
}

impl User {
    /// Hashes imported from Jellyfin are checked once, then replaced by a Laravel hash.
    pub async fn upgrade_imported_password(&mut self, password: &str) -> laravel::Result<bool> {
        if !self.password.as_str().starts_with("$PBKDF2") || !crate::jellyfin::password::verify(self.password.as_str(), password) {
            return Ok(false);
        }
        update!(self { password: password }).await?;
        Ok(true)
    }
}
