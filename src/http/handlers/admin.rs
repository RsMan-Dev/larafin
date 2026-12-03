//! The administration page: users and libraries, for administrators only.

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::jobs::ScanLibrary;
use crate::models::{Item, Library, User};
use crate::policies::AdminPolicy;

#[laravel::input]
#[validate(authorize(AdminPolicy::manage))]
pub struct NewUser {
    #[validate(required, unique(User::name))]
    name: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    is_admin: bool,
}

#[laravel::input]
#[validate(authorize(AdminPolicy::manage))]
pub struct EditUser {
    #[serde(default)]
    is_admin: bool,
    #[serde(default)]
    is_disabled: bool,
    password: Option<Password>,
}

#[laravel::input]
#[validate(authorize(AdminPolicy::manage))]
pub struct NewLibrary {
    #[validate(required)]
    name: String,
    #[validate(required, one_of("movies", "tvshows", "boxsets"))]
    kind: String,
    path: Option<String>,
}

#[derive(Serialize)]
struct AdminUser {
    id: Uuid,
    name: String,
    is_admin: bool,
    is_disabled: bool,
    last_login_at: Option<Timestamp>,
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let users = User::query()
        .order_by(User::name)
        .get()
        .await?
        .into_iter()
        .map(|u| AdminUser { id: u.id, name: u.name, is_admin: u.is_admin, is_disabled: u.is_disabled, last_login_at: u.last_login_at })
        .collect::<Vec<_>>();
    let libraries = Library::query().order_by(Library::name).get().await?;
    Ok(inertia::render("Admin", props! { users, libraries }))
}

pub async fn store_user(Authenticated(user): Authenticated<User>, form: Valid<NewUser>) -> laravel::Result<Redirect> {
    user.authorize(AdminPolicy::manage, ()).await?;
    create!(User { name: &form.name, password: form.password.as_str(), is_admin: form.is_admin }).await?;
    Ok(redirect!(show))
}

pub async fn update_user(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>, form: Valid<EditUser>) -> laravel::Result<Redirect> {
    user.authorize(AdminPolicy::manage, ()).await?;
    if id == user.id && (form.is_disabled || !form.is_admin) {
        invalid!(is_admin => "Vous ne pouvez pas retirer vos propres droits ni désactiver votre compte.");
    }
    let mut target = User::find_or_fail(id).await?;
    update!(target { is_admin: form.is_admin, is_disabled: form.is_disabled }).await?;
    if let Some(password) = form.password.as_ref().filter(|p| !p.as_str().is_empty()) {
        update!(target { password: password.as_str() }).await?;
    }
    Ok(redirect!(show))
}

pub async fn delete_user(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    user.authorize(AdminPolicy::manage, ()).await?;
    if id == user.id {
        invalid!(id => "Vous ne pouvez pas supprimer votre propre compte.");
    }
    User::query().filter(User::id.eq(id)).delete().await?;
    Ok(redirect!(show))
}

pub async fn store_library(Authenticated(user): Authenticated<User>, form: Valid<NewLibrary>) -> laravel::Result<Redirect> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let paths: Vec<&String> = form.path.iter().collect();
    create!(Library { name: &form.name, kind: &form.kind, paths: json!(paths) }).await?;
    Ok(redirect!(show))
}

pub async fn delete_library(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    user.authorize(AdminPolicy::manage, ()).await?;
    // Items would otherwise stay as orphans: the foreign key only nulls library_id.
    Item::query().filter(Item::library_id.eq(id)).delete().await?;
    Library::query().filter(Library::id.eq(id)).delete().await?;
    Ok(redirect!(show))
}

pub async fn scan_library(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Library::find_or_fail(id).await?;
    ScanLibrary { library_id: id }.dispatch().await?;
    Ok(redirect!(show).with("status", "Scan lancé"))
}
