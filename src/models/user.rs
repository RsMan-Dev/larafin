use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

#[model]
#[serde(rename_all = "PascalCase")]
#[derive(Authenticatable)]
pub struct User {
    pub id: Uuid,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[default]
    #[serde(skip)]
    pub is_admin: bool,
    #[default]
    #[serde(skip)]
    pub is_disabled: bool,
    #[serde(skip)]
    pub policy: Option<serde_json::Value>,
    pub configuration: Option<serde_json::Value>,
    #[serde(rename = "LastLoginDate")]
    pub last_login_at: Option<Timestamp>,
    #[serde(rename = "LastActivityDate")]
    pub last_activity_at: Option<Timestamp>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[serde(skip)]
    pub created_at: Timestamp,
    #[serde(skip)]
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
