use laravel::cache;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_defaults::defaults;
use larafin_db::User;
use larafin_ids::parse_id;
use larafin_sessions::{Capabilities, key};

use crate::commands::{GENERAL_COMMANDS, known};
use crate::target::target;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitiesQuery {
    playable_media_types: Option<String>,
    supported_commands: Option<String>,
    #[serde(default)]
    supports_media_control: bool,
    #[serde(default = "defaults::yes")]
    supports_persistent_identifier: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IdQuery {
    id: Option<String>,
}

/// The session the capabilities are reported for: the caller's own unless `id` names one it may control.
async fn reported_session(me: &User, id: Option<String>, request: &Request) -> laravel::Result<i64> {
    match id.filter(|id| !id.is_empty()) {
        Some(id) => target(me, &id).await,
        None => Ok(larafin_accounts::session(request).await?.id),
    }
}

/// `POST /sessions/capabilities`: the session reports its capabilities as comma lists.
pub async fn capabilities(Authenticated(me): Authenticated<User>, Query(q): Query<CapabilitiesQuery>, Query(id): Query<IdQuery>, request: Request) -> laravel::Result<NoContent> {
    let list = |text: Option<String>| text.map(|t| larafin_media_source::csv(&t)).unwrap_or_default();
    let commands = list(q.supported_commands);
    commands.iter().try_for_each(|c| known(&GENERAL_COMMANDS, c))?;
    let reported = Capabilities {
        playable_media_types: list(q.playable_media_types),
        supported_commands: commands,
        supports_media_control: q.supports_media_control,
        supports_persistent_identifier: q.supports_persistent_identifier,
        device_profile: None,
    };
    remember(reported_session(&me, id.id, &request).await?, reported).await
}

/// `POST /sessions/capabilities/full`: the same, as a capabilities body.
pub async fn full_capabilities(Authenticated(me): Authenticated<User>, Query(id): Query<IdQuery>, input: ValidRequest<Capabilities>) -> laravel::Result<NoContent> {
    let (reported, request) = input.into_parts();
    // The profile a device registers is kept for it too, as a PlaybackInfo's is (`client`).
    if let Some(profile) = reported.device_profile.clone().and_then(|p| serde_json::from_value::<larafin_stream_decision::DeviceProfile>(p).ok())
        && let Ok(signed_in) = larafin_accounts::device(&request).await
    {
        larafin_device_profiles::store(&signed_in.device_id, &profile).await?;
    }
    remember(reported_session(&me, id.id, &request).await?, reported).await
}

async fn remember(session: i64, reported: Capabilities) -> laravel::Result<NoContent> {
    cache::put(&key(session, "capabilities"), reported, 30.days()).await?;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportViewingQuery {
    session_id: Option<String>,
    item_id: String,
}

/// `POST /sessions/viewing`: the session (the caller's unless `sessionId` names one) now shows the item.
pub async fn now_viewing(Authenticated(me): Authenticated<User>, Query(q): Query<ReportViewingQuery>, request: Request) -> laravel::Result<NoContent> {
    let session = reported_session(&me, q.session_id, &request).await?;
    match parse_id(&q.item_id) {
        Some(id) => cache::put(&key(session, "viewing"), id, 1.day()).await?,
        None => {
            cache::forget(&key(session, "viewing")).await?;
        }
    }
    Ok(NoContent)
}
