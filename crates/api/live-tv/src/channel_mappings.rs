//! The pairs of a tuner channel and a guide channel: the options a mapping picks from, and the mapping itself.

use std::collections::HashMap;

use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde::Serialize;

use larafin_db::{AdminPolicy, Channel, ListingProvider, User};
use larafin_json::Json;
use larafin_live_tv::uuid;

use crate::query::Target;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct NameValue {
    name: String,
    value: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Mapping {
    name: String,
    provider_channel_name: String,
    provider_channel_id: String,
    id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MappingOptions {
    tuner_channels: Vec<NameValue>,
    provider_channels: Vec<NameValue>,
    mappings: Vec<Mapping>,
    provider_name: &'static str,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MapChannel {
    provider_id: String,
    tuner_channel_id: String,
    provider_channel_id: String,
}

/// `GET /live_tv/channel_mapping_options?providerId=`: the tuner channels, the guide's channels and the pairs mapped so far.
pub async fn channel_mapping_options(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<Json<MappingOptions>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let provider = ListingProvider::find(uuid(q.provider_id.as_deref())?).await?.or_abort(404)?;
    let channels = Channel::query().order_by(Channel::name).get().await?;
    let guide_names: HashMap<&str, &str> = provider.channels.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
    Ok(Json(MappingOptions {
        tuner_channels: channels.iter().map(|c| NameValue { name: c.name.clone(), value: c.id.simple().to_string() }).collect(),
        provider_channels: provider.channels.iter().map(|c| NameValue { name: c.name.clone(), value: c.id.clone() }).collect(),
        mappings: channels
            .iter()
            .filter_map(|c| {
                let guide = c.guide_id.as_deref()?;
                Some(Mapping { name: c.name.clone(), provider_channel_name: guide_names.get(guide).copied().unwrap_or_default().to_owned(), provider_channel_id: guide.to_owned(), id: c.id.simple().to_string() })
            })
            .collect(),
        provider_name: "XmlTV",
    }))
}

/// `POST /live_tv/channel_mappings`: pairs a tuner channel with a guide channel; the refresh then reads its programmes.
pub async fn map_channel(Authenticated(me): Authenticated<User>, Valid(body): Valid<MapChannel>) -> laravel::Result<Json<Mapping>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let provider = ListingProvider::find(uuid(Some(&body.provider_id))?).await?.or_abort(404)?;
    let mut channel = Channel::find(uuid(Some(&body.tuner_channel_id))?).await?.or_abort(404)?;
    // Jellyfin answers the mapping it has just set (TunerChannelMapping), not the channel.
    let provider_channel_name = provider.channels.iter().find(|c| c.id == body.provider_channel_id).map(|c| c.name.clone()).unwrap_or_default();
    update!(channel { guide_id: Some(body.provider_channel_id.clone()) }).await?;
    Ok(Json(Mapping { name: channel.name.clone(), provider_channel_name, provider_channel_id: body.provider_channel_id, id: channel.id.simple().to_string() }))
}
