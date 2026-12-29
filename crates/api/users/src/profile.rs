//! A user's own record and preferences: `/Users/Me`, `/Users/{id}`, and the display and playback settings.

use laravel::http::NoContent;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_accounts::{UserChoice, UserResource, UserView, target};
use larafin_db::{AdminPolicy, LazyJson, User, UserConfiguration};
use larafin_scoped::Scoped;
use larafin_server_info::RECEIVERS;
use larafin_settings::server_id;

/// `GET /Users/Me`: the caller's own record.
pub async fn me(Authenticated(user): Authenticated<User>) -> laravel::Result<Scoped<UserView, UserResource>> {
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, UserResource(user)))
}

/// `GET /Users/{id}`: any signed-in caller reads any user, as Jellyfin.
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Scoped<UserView, UserResource>> {
    let id = larafin_ids::parse_id(&id).or_abort(404)?;
    let user = if id == me.id { me } else { User::find(id).await?.or_abort(404)? };
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, UserResource(user)))
}

/// `POST /Users/Configuration?userId=`: display and playback preferences, kept as sent but for an unknown cast receiver, which keeps the saved one.
pub async fn configuration(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Valid(configuration): Valid<UserConfiguration>) -> laravel::Result<NoContent> {
    save_configuration(&me, choice.user_id.as_deref(), configuration).await
}

/// `POST /Users/{id}/Configuration`, Jellyfin's older route.
pub async fn configuration_of(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Valid(configuration): Valid<UserConfiguration>) -> laravel::Result<NoContent> {
    save_configuration(&me, Some(&id), configuration).await
}

async fn save_configuration(me: &User, id: Option<&str>, mut configuration: UserConfiguration) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::edit_preferences, ()).await?;
    let mut user = target(me, id).await?;
    if !RECEIVERS.iter().any(|r| configuration.cast_receiver_id.as_deref() == Some(r.id)) {
        configuration.cast_receiver_id = user.configuration.as_ref().and_then(|c| c.cast_receiver_id.clone()).or_else(|| Some(RECEIVERS[0].id.into()));
    }
    update!(user { configuration: Some(LazyJson::from(configuration)) }).await?;
    larafin_accounts::forget().await?;
    Ok(NoContent)
}
