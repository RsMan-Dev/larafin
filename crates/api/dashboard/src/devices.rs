//! The devices that signed in: their list, one device's details and options, and signing one out.

use std::collections::HashMap;

use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde::Serialize;

use larafin_db::{AdminPolicy, Device, User};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_macros::serialize_extension;
use larafin_preferences::Preferences;
use larafin_scoped::{Scope, Scoped};
use larafin_sessions::{Capabilities, date, user_names};

use crate::sessions::Recent;

/// Devices, most recent first.
async fn devices() -> laravel::Result<Vec<Device>> {
    let mut devices = Device::query().filter(Device::api_key.is_null()).get().await?;
    devices.sort_by_key(|d| std::cmp::Reverse(d.last_activity_at.unwrap_or(d.created_at)));
    Ok(devices)
}

/// What a device response knows beyond the device: its user's name, and the custom names `/Devices/Options` set.
#[derive(Default)]
pub struct DeviceView {
    users: HashMap<Uuid, String>,
    custom_names: HashMap<String, String>,
}

impl DeviceView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = DeviceView, model = Device, rename_all = "PascalCase", clone)]
impl DeviceResource {
    #[append]
    fn last_user_name(&self, view: &DeviceView) -> String {
        view.users.get(&self.user_id).cloned().unwrap_or_default()
    }

    #[append]
    fn last_user_id(&self) -> String {
        self.user_id.simple().to_string()
    }

    #[append(null)]
    fn date_last_activity(&self) -> Option<String> {
        date(self.last_activity_at.or(Some(self.created_at)))
    }

    #[append]
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    /// Only `GET /Devices` fills the custom names; `/Devices/Info` leaves the key out.
    #[append]
    fn custom_name(&self, view: &DeviceView) -> Option<String> {
        view.custom_names.get(&self.device_id).cloned()
    }
}

/// `GET /Devices`: one entry per device id, its latest sign-in.
pub async fn device_index(Authenticated(me): Authenticated<User>, prefs: Inject<Preferences>) -> laravel::Result<Scoped<DeviceView, Page<DeviceResource>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let names = prefs.section("devices").await?;
    let view = DeviceView {
        users: user_names().await?,
        custom_names: names.as_object().into_iter().flatten().filter_map(|(id, name)| Some((id.clone(), name.as_str()?.to_owned()))).collect(),
    };
    let mut seen = std::collections::HashSet::new();
    let items: Vec<Device> = devices().await?.into_iter().filter(|d| seen.insert(d.device_id.clone())).collect();
    Ok(Scoped(view, Page { total_record_count: items.len() as u64, start_index: 0, items: items.into_iter().map(DeviceResource).collect(), owner_id: None }))
}

/// `GET /Devices/Info?id=`
pub async fn device_info(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<Scoped<DeviceView, DeviceResource>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let view = DeviceView { users: user_names().await?, ..Default::default() };
    let device = Device::query().filter(Device::api_key.is_null() & Device::device_id.eq(&id)).order_by(Device::last_activity_at.desc()).first().await?.or_abort(404)?;
    Ok(Scoped(view, DeviceResource(device)))
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct DeviceOptions {
    /// Jellyfin's row number, required by its apps; larafin keeps these options in one section, without a row.
    id: i32,
    device_id: String,
    custom_name: Option<String>,
}

/// `GET /Devices/Options?id=`
pub async fn device_options(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>, prefs: Inject<Preferences>) -> laravel::Result<Json<DeviceOptions>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let custom_name = prefs.section("devices").await?[&id].as_str().map(str::to_owned);
    Ok(Json(DeviceOptions { id: 0, device_id: id, custom_name }))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct DeviceOptionsUpdate {
    custom_name: Option<String>,
}

/// `POST /Devices/Options?id=` with `{CustomName}`.
pub async fn device_options_update(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>, prefs: Inject<Preferences>, Valid(body): Valid<DeviceOptionsUpdate>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    let mut names = prefs.section("devices").await?;
    names[&id] = body.custom_name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).into();
    prefs.save("devices", &names).await?;
    Ok(NoContent)
}

/// `DELETE /Devices?id=`: signs the device out.
pub async fn device_destroy(Authenticated(me): Authenticated<User>, Query(q): Query<Recent>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = q.id.or_abort(400)?;
    for device in Device::query().filter(Device::device_id.eq(id.clone())).get().await? {
        Device::query().filter(Device::id.eq(device.id)).delete().await?;
        larafin_accounts::forget().await?;
        larafin_accounts::session_ended(&device, None).await?;
    }
    Ok(NoContent)
}
