use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: Uuid,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    pub is_admin: bool,
    #[default]
    pub is_disabled: bool,
    pub policy: Option<serde_json::Value>,
    pub configuration: Option<serde_json::Value>,
    pub image: Option<serde_json::Value>,
    pub last_login_at: Option<Timestamp>,
    pub last_activity_at: Option<Timestamp>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Timestamp,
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
