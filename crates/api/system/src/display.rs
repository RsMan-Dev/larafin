//! The display preferences a client saves: one row per user, per preference id and per client.

use laravel::http::NoContent;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde_json::Value;

use larafin_casing::snake;
use larafin_db::{DisplayPreference, User};
use larafin_server_info::ClientFilter;

/// `POST /DisplayPreferences/{id}`: stores the body with its top-level keys in snake_case (upsert).
pub async fn update_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>, Valid(body): Valid<larafin_configuration::DisplayPreferencesDto>) -> laravel::Result<NoContent> {
    let Value::Object(sent) = larafin_preferences::sent(body)? else { unreachable!("a struct serializes to an object") };
    let value = Value::Object(sent.into_iter().map(|(k, v)| (snake(&k), v)).collect());
    let client = filters.client.or_abort(400)?;
    DisplayPreference::update_or_create(
        DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client),
        create!(DisplayPreference { value, .. }),
    )
    .await?;
    Ok(NoContent)
}
