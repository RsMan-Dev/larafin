//! The tuner hosts an admin adds, lists and removes, and the HDHomeRun devices the network offers.

use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Valid;
use serde::Serialize;

use larafin_configuration::TunerHostInfo;
use larafin_db::{AdminPolicy, TunerHost, User};
use larafin_json::Json;

use crate::guide::refresh_guide;
use crate::query::Target;

/// `POST /live_tv/tuner_hosts`: an M3U playlist, or an HDHomeRun device whose tuner count it reports.
pub async fn store_tuner_host(Authenticated(me): Authenticated<User>, Valid(info): Valid<TunerHostInfo>) -> laravel::Result<Json<TunerHostInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let (id, kind, url) = (info.id.unwrap_or_default(), info.type_.unwrap_or_default(), info.url.unwrap_or_default());
    if !matches!(kind.as_str(), "m3u" | "hdhomerun") || url.is_empty() {
        return Err(laravel::abort(400));
    }
    let tuner_count = if kind == "hdhomerun" { larafin_live_tv::tuner_count(&url).await? } else { info.tuner_count.unwrap_or_default().max(0) };
    // What a tuner leaves out takes the default of Jellyfin's `TunerHostInfo`.
    let import_favorites_only = info.import_favorites_only.unwrap_or(false);
    let allow_hw_transcoding = info.allow_hw_transcoding.unwrap_or(true);
    let allow_fmp4_transcoding_container = info.allow_fmp4_transcoding_container.unwrap_or(false);
    let allow_stream_sharing = info.allow_stream_sharing.unwrap_or(true);
    let fallback_max_streaming_bitrate = info.fallback_max_streaming_bitrate.unwrap_or(30_000_000).max(0);
    let enable_stream_looping = info.enable_stream_looping.unwrap_or(false);
    let user_agent = info.user_agent.filter(|a| !a.trim().is_empty());
    let ignore_dts = info.ignore_dts.unwrap_or(true);
    let read_at_native_framerate = info.read_at_native_framerate.unwrap_or(false);
    // Jellyfin's SaveTunerHost replaces the tuner of the same id, and adds one otherwise.
    let existing = match larafin_ids::parse_id(&id) {
        Some(id) => TunerHost::find(id).await?,
        None => None,
    };
    let host = match existing {
        Some(mut host) => {
            update!(host { kind: kind, url: url, friendly_name: info.friendly_name, tuner_count: tuner_count, import_favorites_only: import_favorites_only, allow_hw_transcoding: allow_hw_transcoding, allow_fmp4_transcoding_container: allow_fmp4_transcoding_container, allow_stream_sharing: allow_stream_sharing, fallback_max_streaming_bitrate: fallback_max_streaming_bitrate, enable_stream_looping: enable_stream_looping, user_agent: user_agent, ignore_dts: ignore_dts, read_at_native_framerate: read_at_native_framerate }).await?;
            host
        }
        None => create!(TunerHost { kind, url, friendly_name: info.friendly_name, tuner_count, import_favorites_only, allow_hw_transcoding, allow_fmp4_transcoding_container, allow_stream_sharing, fallback_max_streaming_bitrate, enable_stream_looping, user_agent, ignore_dts, read_at_native_framerate }).await?,
    };
    store_tuner_hosts().await?;
    refresh_guide().await;
    Ok(Json(host_info(host)))
}

fn host_info(host: TunerHost) -> TunerHostInfo {
    TunerHostInfo {
        id: Some(host.id.simple().to_string()),
        type_: Some(host.kind),
        url: Some(host.url),
        friendly_name: host.friendly_name,
        tuner_count: Some(host.tuner_count),
        import_favorites_only: Some(host.import_favorites_only),
        allow_hw_transcoding: Some(host.allow_hw_transcoding),
        allow_fmp4_transcoding_container: Some(host.allow_fmp4_transcoding_container),
        allow_stream_sharing: Some(host.allow_stream_sharing),
        fallback_max_streaming_bitrate: Some(host.fallback_max_streaming_bitrate),
        enable_stream_looping: Some(host.enable_stream_looping),
        user_agent: host.user_agent,
        ignore_dts: Some(host.ignore_dts),
        read_at_native_framerate: Some(host.read_at_native_framerate),
        ..Default::default()
    }
}

/// Writes the tuners into `livetv.json`'s `TunerHosts`, where Jellyfin keeps them and the dashboard lists them from.
async fn store_tuner_hosts() -> laravel::Result<()> {
    let hosts: Vec<TunerHostInfo> = TunerHost::query().get().await?.into_iter().map(host_info).collect();
    let mut stored = laravel::resolve::<larafin_preferences::Preferences>().await?.section("livetv").await?;
    stored["TunerHosts"] = serde_json::to_value(hosts)?;
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("livetv", &stored).await
}

/// `DELETE /live_tv/tuner_hosts?id=`: its channels and their programmes go with it.
pub async fn destroy_tuner_host(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    // Jellyfin answers 204 whatever the id: an unknown or unreadable one removes nothing.
    let host = match q.id.as_deref().and_then(larafin_ids::parse_id) {
        Some(id) => TunerHost::find(id).await?,
        None => None,
    };
    if let Some(host) = host {
        host.delete().await?;
        store_tuner_hosts().await?;
        refresh_guide().await;
    }
    Ok(NoContent)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct TunerType {
    name: &'static str,
    id: &'static str,
}

/// `GET /live_tv/tuner_hosts/types`
pub async fn tuner_types(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<[TunerType; 2]>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    Ok(Json([TunerType { name: "M3U Tuner", id: "m3u" }, TunerType { name: "HD Homerun", id: "hdhomerun" }]))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverQuery {
    #[serde(default)]
    new_devices_only: bool,
}

/// `GET /live_tv/tuners/discover`: the HDHomeRun devices of the local network; `newDevicesOnly` leaves out the ones added.
pub async fn discover(Authenticated(me): Authenticated<User>, Query(query): Query<DiscoverQuery>) -> laravel::Result<Json<Vec<TunerHostInfo>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut found = larafin_live_tv::discover().await;
    if query.new_devices_only {
        // shortcut: Jellyfin matches the added devices by DeviceId, which we do not store; the address stands for it.
        let added: Vec<String> = TunerHost::query().get().await?.into_iter().map(|h| h.url.trim_end_matches('/').trim_start_matches("http://").to_ascii_lowercase()).collect();
        found.retain(|d| !d.url.as_deref().is_some_and(|u| added.contains(&u.trim_start_matches("http://").to_ascii_lowercase())));
    }
    Ok(Json(found))
}

/// `POST /live_tv/tuners/{id}/reset`: Jellyfin's own live TV service resets nothing either (`DefaultLiveTvService.ResetTuner`).
pub async fn reset_tuner(Authenticated(me): Authenticated<User>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(NoContent)
}
