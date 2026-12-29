//! The guide providers an admin adds, lists and removes: XMLTV files and URLs, and SchedulesDirect accounts with their lineups.

use laravel::http::NoContent;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::Valid;
use laravel::{db, storage};
use serde::Serialize;

use larafin_configuration::ListingsProviderInfo;
use larafin_db::{AdminPolicy, ListingProvider, User};
use larafin_item_resources::NameId;
use larafin_json::Json;
use larafin_live_tv::uuid;

use crate::channel_mappings::NameValue;
use crate::guide::refresh_guide;
use crate::query::Target;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveOptions {
    pw: Option<String>,
    validate_login: Option<bool>,
    validate_listings: Option<bool>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LineupQuery {
    id: Option<String>,
    #[serde(rename = "type")]
    type_: Option<String>,
    location: Option<String>,
    country: Option<String>,
}

/// `POST /live_tv/listing_providers`: an XMLTV guide by URL or by path on the media disk, or a SchedulesDirect account.
/// As Jellyfin's `AddListingProvider`, a `pw` is hashed into the password before the validation.
pub async fn store_listing_provider(Authenticated(me): Authenticated<User>, Query(q): Query<SaveOptions>, Valid(info): Valid<ListingsProviderInfo>) -> laravel::Result<Json<ListingsProviderInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let kind = info.type_.unwrap_or_default();
    let password = match q.pw.filter(|p| !p.is_empty()) {
        Some(pw) => Some(larafin_live_tv::password_hash(&pw)),
        None => info.password.filter(|p| !p.is_empty()),
    };
    let provider = match kind.as_str() {
        "xmltv" => {
            let path = info.path.unwrap_or_default();
            if path.is_empty() || path.split('/').any(|s| s == "..") {
                return Err(laravel::abort(400));
            }
            // As Jellyfin's XmlTv Validate: a local file must exist, a URL is taken as valid; its error is an unhandled 500.
            if !path.starts_with("http") && !storage::disk("media")?.exists(larafin_live_tv::media_path(&path)).await? {
                return Err(laravel::abort(500));
            }
            create!(ListingProvider { kind, path, channels: db::Json(Vec::new()), password }).await?
        }
        "SchedulesDirect" => {
            let (username, lineup) = (info.username.clone().unwrap_or_default(), info.listings_id.clone().unwrap_or_default());
            let account = larafin_live_tv::Account { username: &username, password: password.as_deref().unwrap_or_default(), lineup: &lineup };
            larafin_live_tv::validate(account, q.validate_login.unwrap_or(false), q.validate_listings.unwrap_or(false)).await?;
            create!(ListingProvider {
                kind,
                path: String::new(),
                channels: db::Json(Vec::new()),
                password,
                username: info.username,
                listings_id: info.listings_id,
                zip_code: info.zip_code,
                country: info.country,
            })
            .await?
        }
        _ => return Err(laravel::abort(400)),
    };
    store_listing_providers().await?;
    refresh_guide().await;
    Ok(Json(ListingsProviderInfo {
        id: Some(provider.id.simple().to_string()),
        type_: Some(provider.kind),
        path: Some(provider.path).filter(|p| !p.is_empty()),
        username: provider.username,
        listings_id: provider.listings_id,
        zip_code: provider.zip_code,
        country: provider.country,
        ..Default::default()
    }))
}

/// Writes the guide providers into `livetv.json`'s `ListingProviders`, where the dashboard lists them from.
async fn store_listing_providers() -> laravel::Result<()> {
    let providers: Vec<ListingsProviderInfo> = ListingProvider::query().get().await?.into_iter().map(|p| ListingsProviderInfo { id: Some(p.id.simple().to_string()), type_: Some(p.kind), path: Some(p.path), ..Default::default() }).collect();
    let mut stored = laravel::resolve::<larafin_preferences::Preferences>().await?.section("livetv").await?;
    stored["ListingProviders"] = serde_json::to_value(providers)?;
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("livetv", &stored).await
}

/// `DELETE /live_tv/listing_providers?id=`
pub async fn destroy_listing_provider(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    // As `destroy_tuner_host`: 204 whatever the id.
    let provider = match q.id.as_deref().and_then(larafin_ids::parse_id) {
        Some(id) => ListingProvider::find(id).await?,
        None => None,
    };
    if let Some(provider) = provider {
        provider.delete().await?;
        store_listing_providers().await?;
        refresh_guide().await;
    }
    Ok(NoContent)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct DefaultListingProvider {
    enabled_tuners: [&'static str; 0],
    enable_all_tuners: bool,
    news_categories: [&'static str; 4],
    sports_categories: [&'static str; 4],
    kids_categories: [&'static str; 5],
    movie_categories: [&'static str; 1],
    channel_mappings: [NameValue; 0],
}

/// `GET /live_tv/listing_providers/default`: a fresh `ListingsProviderInfo`'s constructor defaults; no id or type.
pub async fn default_listing_provider(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<DefaultListingProvider>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    Ok(Json(DefaultListingProvider {
        enabled_tuners: [],
        enable_all_tuners: true,
        news_categories: ["news", "journalism", "documentary", "current affairs"],
        sports_categories: ["sports", "basketball", "baseball", "football"],
        kids_categories: ["kids", "family", "children", "childrens", "disney"],
        movie_categories: ["movie"],
        channel_mappings: [],
    }))
}

/// `GET /live_tv/listing_providers/lineups?id=&type=&location=&country=`: a SchedulesDirect account's headends for the postal code,
/// else the guide channels of the provider. Without a provider id a SchedulesDirect lookup has no account, so it is a 400.
pub async fn lineups(Authenticated(me): Authenticated<User>, Query(q): Query<LineupQuery>) -> laravel::Result<Json<Vec<NameId>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    if q.id.as_deref().is_none_or(str::is_empty) && q.type_.as_deref() == Some("SchedulesDirect") {
        return Err(laravel::abort(401));
    }
    let provider = ListingProvider::find(uuid(q.id.as_deref())?).await?.or_abort(404)?;
    if provider.kind == "SchedulesDirect" {
        let (username, password) = (provider.username.clone().unwrap_or_default(), provider.password.as_ref().map(|p| p.as_str().to_owned()).unwrap_or_default());
        let account = larafin_live_tv::Account { username: &username, password: &password, lineup: "" };
        let mut session = larafin_live_tv::Session::open(account).await?;
        session.check_online().await?;
        let headends = session.headends(q.country.as_deref().unwrap_or_default(), q.location.as_deref().unwrap_or_default()).await?;
        return Ok(Json(headends.into_iter().map(|(name, id)| NameId { name, id }).collect()));
    }
    Ok(Json(provider.channels.iter().map(|c| NameId { name: c.name.clone(), id: c.id.clone() }).collect()))
}

/// `GET /live_tv/listing_providers/schedules_direct/countries`: SchedulesDirect's own list, passed on as it answers.
pub async fn countries(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<serde_json::Value>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(larafin_live_tv::countries().await?))
}
