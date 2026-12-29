//! Managing the users: the administrators' list, creation, renaming, deletion, and the policy each user has.

use laravel::hash::PasswordHash;
use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, Valid, ValidRequest, ValidatesRequest};

use larafin_accounts::{UserChoice, UserResource, UserView, target};
use larafin_db::{Activity, AdminPolicy, Device, User, UserPolicy};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserFilter {
    is_hidden: Option<bool>,
    is_disabled: Option<bool>,
}

/// `GET /Users`: every user to any signed-in caller, filtered by `isHidden` and `isDisabled`, sorted by name.
pub async fn index(Authenticated(_): Authenticated<User>, Query(f): Query<UserFilter>) -> laravel::Result<Scoped<UserView, Vec<UserResource>>> {
    let users: Vec<User> = User::query().order_by(User::name).get().await?.into_iter().filter(|u| {
        f.is_disabled.is_none_or(|d| d == u.is_disabled) && f.is_hidden.is_none_or(|h| h == larafin_db::policy(u).is_hidden)
    }).collect();
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, users.into_iter().map(UserResource).collect()))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct NewUser {
    #[validate(required, max_length(255))]
    name: String,
    password: Option<String>,
}

impl ValidatesRequest for NewUser {
    async fn authorize(_: &Request) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn rules(&self, _: &Request, rules: Rules) -> laravel::Result<Rules> {
        username(rules)
    }
}

/// Jellyfin's `ThrowIfInvalidUsername`: letters, digits and ` -'._@+`, with no space at either end.
fn username(rules: Rules) -> laravel::Result<Rules> {
    Ok(rules.field("Name", [Rule::regex(r"\A[\w\-'.@+]([\w \-'.@+]*[\w\-'.@+])?\z")?]))
}

/// `POST /Users/New`
pub async fn store(Authenticated(me): Authenticated<User>, Valid(new): Valid<NewUser>) -> laravel::Result<Scoped<UserView, UserResource>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let name = new.name.as_str();
    if User::named(name).await?.is_some() {
        return Err(laravel::abort(400));
    }
    let password = new.password.unwrap_or_default();
    let user = if password.is_empty() {
        create!(User { name: name, password: PasswordHash::from("") }).await?
    } else {
        let mut user = create!(User { name: name, password: &password }).await?;
        larafin_accounts::keep(&mut user, &password).await?;
        user
    };
    larafin_extensions::dispatch(larafin_extensions::EventKind::UserCreated, Some(user.id), None, ());
    Activity::log("UserCreated", larafin_server_text::server("UserCreatedWithName", &[&user.name]).await?, None, Some(user.id), None).await?;
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, UserResource(user)))
}

/// `DELETE /Users/{id}`: an admin removes anyone but themselves.
pub async fn destroy(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = larafin_ids::parse_id(&id).or_abort(404)?;
    if id == me.id {
        return Err(laravel::abort(403));
    }
    let user = User::find(id).await?.or_abort(404)?;
    User::query().filter(User::id.eq(id)).delete().await?;
    larafin_accounts::forget().await?;
    Activity::log("UserDeleted", larafin_server_text::server("UserDeletedWithName", &[&user.name]).await?, None, None, None).await?;
    larafin_extensions::dispatch(larafin_extensions::EventKind::UserDeleted, Some(user.id), None, &user.name);
    Ok(NoContent)
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Rename {
    #[validate(max_length(255))]
    name: Option<String>,
}

impl ValidatesRequest for Rename {
    async fn authorize(_: &Request) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn rules(&self, _: &Request, rules: Rules) -> laravel::Result<Rules> {
        username(rules)
    }
}

/// `POST /Users?userId=`: renames a user.
pub async fn update(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Valid(body): Valid<Rename>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::edit_preferences, ()).await?;
    let mut user = target(&me, choice.user_id.as_deref()).await?;
    let name = body.name.as_deref().filter(|n| !n.is_empty()).or_abort(400)?;
    if User::named(name).await?.is_some_and(|other| other.id != user.id) {
        return Err(laravel::abort(400));
    }
    update!(user { name: name }).await?;
    larafin_accounts::forget().await?;
    Ok(NoContent)
}

/// The two flags kept in columns; a missing one keeps the user's current value.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct PolicyFlags {
    is_administrator: Option<bool>,
    is_disabled: Option<bool>,
}

/// `POST /Users/{id}/Policy`: admin and disabled flags live in columns, the rest is kept as sent.
pub async fn policy(Authenticated(me): Authenticated<User>, Params(id): Params<String>, input: ValidRequest<UserPolicy>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut user = target(&me, Some(&id)).await?;
    // Read twice: the policy keeps every field as sent, the flags fall back to the user's current values.
    let (mut policy, request) = input.into_parts();
    let flags: PolicyFlags = request.parse()?;
    let is_admin = flags.is_administrator.unwrap_or(user.is_admin);
    let is_disabled = flags.is_disabled.unwrap_or(user.is_disabled);
    // Jellyfin's UpdateUserPolicy: the last administrator keeps access, an administrator is never disabled, the last enabled user stays enabled.
    if user.is_admin && !is_admin && User::query().filter(User::is_admin.eq(true)).count().await? == 1 {
        return Err(laravel::abort(403));
    }
    if is_disabled && user.is_admin {
        return Err(laravel::abort(403));
    }
    if is_disabled && !user.is_disabled {
        if User::query().filter(User::is_disabled.eq(false)).count().await? == 1 {
            return Err(laravel::abort(403));
        }
        Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null()).delete().await?;
    }
    // Jellyfin keeps 0 as its default of three attempts; the failed-attempt count is taken as sent, as Jellyfin's UpdatePolicyAsync does.
    if policy.login_attempts_before_lockout == 0 {
        policy.login_attempts_before_lockout = 3;
    }
    update!(user { is_admin: is_admin, is_disabled: is_disabled, policy: Some(policy) }).await?;
    larafin_accounts::forget().await?;
    Ok(NoContent)
}
