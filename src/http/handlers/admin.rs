//! The dashboard pages: admins only; each page reads and writes through the Jellyfin API.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::User;
use crate::policies::AdminPolicy;

/// Section in the URL, then the page that shows it.
const PAGES: [(&str, &str); 16] = [
    ("dashboard", "Admin/Dashboard"),
    ("activity", "Admin/Activity"),
    ("devices", "Admin/Devices"),
    ("logs", "Admin/Logs"),
    ("users", "Admin/Users"),
    ("keys", "Admin/Keys"),
    ("libraries", "Admin/Libraries"),
    ("playback", "Admin/Playback"),
    ("general", "Admin/General"),
    ("networking", "Admin/Networking"),
    ("tasks", "Admin/Tasks"),
    ("extensions", "Admin/Extensions"),
    ("backups", "Admin/Backups"),
    ("metadata", "Admin/MetadataManager"),
    ("livetv", "Admin/LiveTv"),
    ("livetv-dvr", "Admin/LiveTvRecordings"),
];

pub async fn dashboard(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    page(&user, "dashboard".into(), None).await
}

pub async fn section(Authenticated(user): Authenticated<User>, Params(section): Params<String>) -> laravel::Result<Page> {
    page(&user, section, None).await
}

/// `users/{id}` edits one user (`new` creates one); other sections take no id.
pub async fn user(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Page> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Ok(inertia::render("Admin/User", props! { section => "users", id }))
}

/// `extensions/{id}`: one extension's settings and tasks.
pub async fn extension(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Page> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Ok(inertia::render("Admin/Extension", props! { section => "extensions", id }))
}

async fn page(user: &User, section: String, id: Option<String>) -> laravel::Result<Page> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let component = PAGES.iter().find(|(name, _)| *name == section).map(|(_, page)| *page).or_abort(404)?;
    Ok(inertia::render(component, props! { section, id }))
}
