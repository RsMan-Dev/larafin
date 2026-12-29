use laravel::validation::{Rule, Rules, Valid, ValidRequest, ValidatesRequest};
use laravel::hash::{self, PasswordHash};
use laravel::config::Section;
use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use crate::jellyfin::scoped::{Scope, Scoped};
use larafin_settings::{Server, server_id};
use crate::jellyfin::resources;
use crate::jellyfin::api::system::RECEIVERS;
use crate::jellyfin::auth;
use crate::jellyfin::strings;
use crate::models::{Activity, Device, Image, LazyJson, User, UserConfiguration, UserPolicy};
use crate::policies::AdminPolicy;

/// What a user's JSON needs from the request: the server's id.
#[derive(Default)]
pub struct UserView {
    pub server_id: String,
}

impl UserView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[larafin_macros::serialize_extension(view = UserView, model = User, rename_all = "PascalCase", clone)]
impl UserResource {
    #[append]
    fn server_id(&self, view: &UserView) -> String {
        view.server_id.clone()
    }

    #[append]
    fn has_password(&self) -> bool {
        true
    }

    #[append]
    fn has_configured_password(&self) -> bool {
        true
    }

    #[append(null)]
    fn last_login_date(&self) -> Option<String> {
        self.last_login_at.map(|t| t.to_string())
    }

    #[append(null)]
    fn last_activity_date(&self) -> Option<String> {
        self.last_activity_at.map(|t| t.to_string())
    }

    #[append(rename = "Configuration")]
    fn json_configuration(&self) -> UserConfiguration {
        self.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default()
    }

    #[append(rename = "Policy")]
    fn json_policy(&self) -> UserPolicy {
        resources::policy(self)
    }

    #[append]
    fn enable_auto_login(&self) -> bool {
        false
    }

    #[append]
    fn has_configured_easy_password(&self) -> bool {
        false
    }

    #[append]
    fn primary_image_tag(&self) -> Option<String> {
        self.image.as_ref().map(|i| Image::cache_tag(i.value()))
    }
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Credentials {
    username: String,
    pw: Option<String>,
}

/// `POST /Users/AuthenticateByName`: issues a device token. Imported Jellyfin hashes are
/// checked once, then replaced by a Laravel hash.
pub async fn authenticate_by_name(input: ValidRequest<Credentials>) -> laravel::Result<Scoped<UserView, SignIn>> {
    let (credentials, request) = input.into_parts();
    let pw = credentials.pw.unwrap_or_default();
    // an `auth` extension (a directory server) decides first, and may create the account
    let decided = crate::extensions::calls::check_password(&credentials.username, &pw).await;
    let Some(mut user) = User::named(&credentials.username).await? else {
        return refused(&credentials.username, &request).await;
    };
    let verified = match decided {
        Some(ok) => ok,
        None => verify(&mut user, &pw).await?,
    };
    if !verified {
        return refused(&user.name, &request).await;
    }
    if decided.is_none() && !pw.is_empty() && hash::needs_rehash(&user.password) {
        update!(user { password: &pw, last_login_at: laravel::now(), last_activity_at: laravel::now() }).await?;
    } else {
        update!(user { last_login_at: laravel::now(), last_activity_at: laravel::now() }).await?;
    }
    auth::forget();
    sign_in(&user, &request).await
}

/// Checks `password` as Jellyfin does: a wrong one counts towards the lockout, a right one clears the count.
pub(crate) async fn verify(user: &mut User, password: &str) -> laravel::Result<bool> {
    crate::jellyfin::password::upgrade_imported(user, password).await?;
    // Jellyfin: a user with no password (stored empty) signs in with an empty one, and only with it.
    let accepted = if user.password.as_str().is_empty() { password.is_empty() } else { hash::check(password, &user.password).await };
    if !accepted {
        failed_attempt(user).await?;
        return Ok(false);
    }
    let mut policy = user.policy.clone().unwrap_or_default();
    if policy.invalid_login_attempt_count != 0 && !user.is_disabled {
        policy.invalid_login_attempt_count = 0;
        update!(user { policy: Some(policy) }).await?;
        auth::forget();
    }
    if user.jellyfin_password.is_none() && !password.is_empty() {
        crate::jellyfin::password::keep(user, password).await?;
    }
    Ok(true)
}

/// Jellyfin's `IncrementInvalidLoginAttemptCount`: a wrong password counts, and the limit disables the account.
async fn failed_attempt(user: &mut User) -> laravel::Result<()> {
    if user.is_disabled {
        return Ok(());
    }
    let mut policy = user.policy.clone().unwrap_or_default();
    policy.invalid_login_attempt_count += 1;
    let locked = lockout_limit(policy.login_attempts_before_lockout).is_some_and(|limit| policy.invalid_login_attempt_count >= limit);
    update!(user { policy: Some(policy), is_disabled: locked }).await?;
    auth::forget();
    if locked {
        let name = strings::server("UserLockedOutWithName", &[&user.name]).await?;
        Activity::log("UserLockedOut", name, None, Some(user.id), None).await?;
        tracing::warn!(user = %user.name, "account disabled after too many failed sign-ins");
    }
    Ok(())
}

/// Jellyfin's stored lockout: -1 is none, 0 the default of three attempts.
pub(crate) fn lockout_limit(stored: i64) -> Option<i64> {
    match stored {
        ..0 => None,
        0 => Some(3),
        n => Some(n),
    }
}

/// Logs a refused sign-in with the address it came from, then refuses it; Jellyfin ties it to no user.
async fn refused<T>(name: &str, request: &Request) -> laravel::Result<T> {
    let name_line = strings::server("FailedLoginAttemptWithUserName", &[name]).await?;
    Activity::log("AuthenticationFailed", name_line, Some(address(request).await?), None, None).await?;
    Err(laravel::abort(401))
}

/// Issues a device token to `user` for the client named in the request's headers.
pub(crate) async fn sign_in(user: &User, request: &Request) -> laravel::Result<Scoped<UserView, SignIn>> {
    let header = auth::auth_header(request, crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    let field = |name| auth::field(header, name).unwrap_or_default();
    // Jellyfin 12 refuses a sign-in whose client fields are missing, as a legacy-only header leaves them.
    if [field("Client"), field("DeviceId"), field("Device"), field("Version")].iter().any(String::is_empty) {
        return Err(laravel::abort(400));
    }
    if crate::jellyfin::access::refusal(user, request.ip()).await?.is_some() {
        return refused(&user.name, request).await;
    }
    let policy = user.policy.clone().unwrap_or_default();
    // Jellyfin's `CanAccessDevice`: "User is not allowed access from this device."
    if !policy.enable_all_devices && !policy.enabled_devices.iter().any(|d| *d == field("DeviceId")) {
        return Err(laravel::abort(403));
    }
    if policy.max_active_sessions >= 1 {
        let booted = laravel::time::Timestamp::from_second(*super::dashboard::BOOTED)?;
        let others = Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null() & Device::device_id.ne(field("DeviceId")) & Device::last_activity_at.ge(booted)).count().await?;
        if others >= policy.max_active_sessions as u64 {
            return Err(laravel::abort(403));
        }
    }
    let (device, token) = issue_token(user, &field("DeviceId"), &field("Device"), &field("Client"), &field("Version")).await?;
    log_sign_in(user, &field("Device"), &request.ip().to_string()).await?;
    let name = strings::server("AuthenticationSucceededWithUserName", &[&user.name]).await?;
    Activity::log("AuthenticationSucceeded", name, Some(address(request).await?), Some(user.id), None).await?;
    crate::extensions::calls::dispatch(crate::extensions::EventKind::UserSignedIn, Some(user.id), None, field("Client"));

    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, SignIn {
        user: UserResource(user.clone()),
        session_info: SessionInfo {
            id: device.id.to_string(),
            user_id: user.id.simple().to_string(),
            user_name: user.name.clone(),
            device_id: field("DeviceId"),
            device_name: field("Device"),
            client: field("Client"),
            application_version: field("Version"),
            last_activity_date: device.last_activity_at.map(|t| t.to_string()),
            last_playback_check_in: resources::NEVER,
            playable_media_types: Vec::new(),
            is_active: true,
            supports_media_control: false,
            supports_remote_control: false,
            has_custom_device_name: false,
            supported_commands: Vec::new(),
            server_id: server_id().to_owned(),
        },
        access_token: token,
        server_id: server_id().to_owned(),
    }))
}

/// A new session for `user` on one device, replacing the device's previous one; the token is only known here.
pub(crate) async fn issue_token(user: &User, device_id: &str, device_name: &str, client: &str, version: &str) -> laravel::Result<(Device, String)> {
    let token = laravel::str::random(32);
    // A session started before the start time was fixed would be hidden from the sessions list.
    std::sync::LazyLock::force(&super::dashboard::BOOTED);
    Device::query().filter(Device::user_id.eq(user.id) & Device::device_id.eq(device_id)).delete().await?;
    auth::forget();
    let device = create!(Device {
        user_id: user.id,
        access_token: auth::hash(&token),
        device_id: device_id.to_owned(),
        device_name: device_name.to_owned(),
        app_name: client.to_owned(),
        app_version: version.to_owned(),
        last_activity_at: laravel::now(),
    })
    .await?;
    Ok((device, token))
}

/// Jellyfin's sign-in line; an extension's own session is no sign-in, as a plugin's API key is none.
pub(crate) async fn log_sign_in(user: &User, device_name: &str, ip: &str) -> laravel::Result<()> {
    let name = strings::server("UserOnlineFromDevice", &[&user.name, device_name]).await?;
    Activity::log("SessionStarted", name, Some(strings::server("LabelIpAddressValue", &[ip]).await?), Some(user.id), None).await
}

/// The body of a successful sign-in: the user, the new session and its token.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct SignIn {
    user: UserResource,
    session_info: SessionInfo,
    access_token: String,
    server_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct SessionInfo {
    id: String,
    user_id: String,
    user_name: String,
    device_id: String,
    device_name: String,
    client: String,
    application_version: String,
    last_activity_date: Option<String>,
    last_playback_check_in: &'static str,
    playable_media_types: Vec<String>,
    is_active: bool,
    supports_media_control: bool,
    supports_remote_control: bool,
    has_custom_device_name: bool,
    supported_commands: Vec<String>,
    server_id: String,
}

pub async fn me(Authenticated(user): Authenticated<User>) -> laravel::Result<Scoped<UserView, UserResource>> {
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, UserResource(user)))
}

/// `GET /Users/{id}`: any signed-in caller reads any user, as Jellyfin.
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Scoped<UserView, UserResource>> {
    let id = resources::parse_id(&id).or_abort(404)?;
    let user = if id == me.id { me } else { User::find(id).await?.or_abort(404)? };
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, UserResource(user)))
}

/// `GET /Users/Public`: the login screen's users, as Jellyfin: all of them while the wizard runs, then neither hidden nor
/// disabled, allowed on the caller's device, and allowed remote access when the caller is not local.
pub async fn public(server: Section<Server>, request: Request) -> laravel::Result<Scoped<UserView, Vec<UserResource>>> {
    let legacy = super::dashboard::legacy_authorization().await?;
    let device = crate::jellyfin::auth::auth_header(&request, legacy).and_then(|h| crate::jellyfin::auth::field(h, "deviceid")).filter(|d| !d.trim().is_empty());
    let local = crate::jellyfin::access::local(request.ip()).await?;
    let wizard = super::startup::pending(&server).await?;
    let users: Vec<User> = User::query().order_by(User::name).get().await?.into_iter().filter(|u| {
        let p = resources::policy(u);
        wizard || (!u.is_disabled && !p.is_hidden && (local || p.enable_remote_access) && device.as_ref().is_none_or(|d| p.enable_all_devices || p.enabled_devices.contains(d)))
    }).collect();
    Ok(Scoped(UserView { server_id: server_id().to_owned() }, users.into_iter().map(UserResource).collect()))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PasswordChange {
    current_pw: Option<String>,
    new_pw: Option<String>,
    #[serde(default)]
    reset_password: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserChoice {
    user_id: Option<String>,
}

impl UserChoice {
    /// The user `?userId=` names, as Jellyfin's `GetUserId`: the caller when absent, anyone for an admin, else 403.
    pub(crate) async fn user(&self, me: User) -> laravel::Result<User> {
        if self.user_id.is_none() {
            return Ok(me);
        }
        target(&me, self.user_id.as_deref()).await
    }
}

/// `POST /Users/Password?userId=`: a user changes their own password with the current one; an admin sets anyone's.
/// `ResetPassword` clears it. Every other session of the user ends, as Jellyfin's `RevokeUserTokens`.
pub async fn password(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, input: ValidRequest<PasswordChange>) -> laravel::Result<NoContent> {
    change_password(me, choice.user_id, input).await
}

/// `POST /Users/{userId}/Password`: the legacy route Jellyfin keeps, the same as `/Users/Password`.
pub async fn password_of(Authenticated(me): Authenticated<User>, Params(id): Params<String>, input: ValidRequest<PasswordChange>) -> laravel::Result<NoContent> {
    change_password(me, Some(id), input).await
}

async fn change_password(me: User, user_id: Option<String>, input: ValidRequest<PasswordChange>) -> laravel::Result<NoContent> {
    let (change, request) = input.into_parts();
    me.authorize(AdminPolicy::edit_preferences, ()).await?;
    let mut user = target(&me, user_id.as_deref()).await?;
    if !change.reset_password && (!AdminPolicy::manage(&me) || (user_id.is_some() && user.id == me.id)) && !verify(&mut user, &change.current_pw.unwrap_or_default()).await? {
        return Err(laravel::abort(403));
    }
    let new_pw = if change.reset_password { String::new() } else { change.new_pw.unwrap_or_default() };
    if user.is_admin && new_pw.trim().is_empty() {
        return Err(laravel::abort(400));
    }
    set_password(&mut user, &new_pw).await?;
    Activity::log("UserPasswordChanged", strings::server("UserPasswordChangedWithName", &[&user.name]).await?, None, Some(user.id), None).await?;
    if !change.reset_password {
        let current = auth::device(&request).await?;
        Device::query().filter(Device::user_id.eq(user.id) & Device::api_key.is_null() & Device::id.ne(current.id)).delete().await?;
    }
    auth::forget();
    Ok(NoContent)
}

/// Stores `password` as Jellyfin's `ChangePassword`: an empty one leaves the user without a password.
async fn set_password(user: &mut User, password: &str) -> laravel::Result<()> {
    if password.is_empty() {
        update!(user { password: PasswordHash::from(""), jellyfin_password: Option::<String>::None }).await?;
        auth::forget();
        return Ok(());
    }
    update!(user { password: password }).await?;
    crate::jellyfin::password::keep(user, password).await
}

/// `POST /Sessions/Logout`: forgets the device token of this request.
pub async fn logout(request: Request) -> laravel::Result<NoContent> {
    let device = auth::device(&request).await?;
    Device::query().filter(Device::id.eq(device.id)).delete().await?;
    auth::forget();
    session_ended(&device, Some(&request.ip().to_string())).await?;
    Ok(NoContent)
}

/// Jellyfin's "{user} has disconnected from {device}" line, with the address it came from.
pub(crate) async fn session_ended(device: &Device, ip: Option<&str>) -> laravel::Result<()> {
    let user = User::find(device.user_id).await?.map(|u| u.name).unwrap_or_default();
    let name = strings::server("UserOfflineFromDevice", &[&user, &device.device_name]).await?;
    let address = match ip {
        Some(ip) => Some(strings::server("LabelIpAddressValue", &[ip]).await?),
        None => None,
    };
    Activity::log("SessionEnded", name, address, Some(device.user_id), None).await
}

async fn address(request: &Request) -> laravel::Result<String> {
    strings::server("LabelIpAddressValue", &[&request.ip().to_string()]).await
}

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
        f.is_disabled.is_none_or(|d| d == u.is_disabled) && f.is_hidden.is_none_or(|h| h == resources::policy(u).is_hidden)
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
        crate::jellyfin::password::keep(&mut user, &password).await?;
        user
    };
    crate::extensions::calls::dispatch(crate::extensions::EventKind::UserCreated, Some(user.id), None, ());
    Activity::log("UserCreated", strings::server("UserCreatedWithName", &[&user.name]).await?, None, Some(user.id), None).await?;
    let view = UserView { server_id: server_id().to_owned() };
    Ok(Scoped(view, UserResource(user)))
}

/// `DELETE /Users/{id}`: an admin removes anyone but themselves.
pub async fn destroy(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = resources::parse_id(&id).or_abort(404)?;
    if id == me.id {
        return Err(laravel::abort(403));
    }
    let user = User::find(id).await?.or_abort(404)?;
    User::query().filter(User::id.eq(id)).delete().await?;
    auth::forget();
    Activity::log("UserDeleted", strings::server("UserDeletedWithName", &[&user.name]).await?, None, None, None).await?;
    crate::extensions::calls::dispatch(crate::extensions::EventKind::UserDeleted, Some(user.id), None, &user.name);
    Ok(NoContent)
}

/// The user a request targets: `userId` (or the path id) when admin or oneself, else 403.
pub(crate) async fn target(me: &User, id: Option<&str>) -> laravel::Result<User> {
    let id = id.map_or(Some(me.id), resources::parse_id).or_abort(404)?;
    if id == me.id {
        return Ok(me.clone());
    }
    me.authorize(AdminPolicy::manage, ()).await?;
    User::find(id).await?.or_abort(404)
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
    auth::forget();
    Ok(NoContent)
}

/// The two flags kept in columns; a missing one keeps the user's current value.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PolicyFlags {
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
    auth::forget();
    Ok(NoContent)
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
    auth::forget();
    Ok(NoContent)
}
