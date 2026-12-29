//! What a call runs with: the state of its instance, who it serves, and the stream of a route answering in progress.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use larafin_db::{Device, User};
use laravel::str::Uuid;
use wasmtime::StoreLimits;
use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::bindings::larafin;
use crate::extensions::Extensions;

/// Who a call serves: a signed-in user (with the token they called with), or larafin itself.
#[derive(Clone, Default)]
pub struct Caller {
    pub user: Option<Uuid>,
    pub token: Option<String>,
    /// The signed-in user's id, name and administrator flag (`user`).
    pub me: Option<(Uuid, String, bool)>,
    /// The client's address, when the call comes from one; a router call sees it as its own.
    pub ip: Option<IpAddr>,
    /// The scheduled task a `run-task` call reports its progress to.
    pub task: Option<String>,
    /// On a `login` request: the account `sign-in` chose, signed in once the answer is sent.
    pub sign_in: Option<Arc<Mutex<Option<Uuid>>>>,
    /// The request's language (its first `Accept-Language` tag), for `translate`.
    pub locale: Option<String>,
    /// Where a route's streamed answer goes (`stream-open`, `body-write`).
    pub stream: Option<Arc<Port>>,
}

/// A streamed answer's status and headers.
pub type StreamHead = (u16, Vec<(String, String)>);

/// A route's streamed answer: its head goes out once, then its chunks through a bounded channel.
pub struct Port {
    pub head: Mutex<Option<tokio::sync::oneshot::Sender<StreamHead>>>,
    pub body: tokio::sync::mpsc::Sender<Result<Vec<u8>, String>>,
    pub pace: Mutex<Pace>,
}

/// Where a streamed answer stands: its head not out yet, idle since its last write, or a write waiting for the client.
pub enum Pace {
    Head,
    Idle(Instant),
    Sending,
}

/// The extensions' texts, `lang.<language>.yml` flattened to dotted keys: language, then key, then text.
pub type Texts = std::collections::HashMap<String, std::collections::HashMap<String, String>>;

pub(crate) struct State {
    pub(crate) wasi: WasiCtx,
    pub(crate) table: ResourceTable,
    pub(crate) limits: StoreLimits,
    pub(crate) id: Arc<str>,
    pub(crate) name: Arc<str>,
    pub(crate) permissions: Arc<[String]>,
    pub(crate) texts: Arc<Texts>,
    pub(crate) caller: Caller,
    /// When a budgeted call is cut off: its requests give up a second before.
    pub(crate) deadline: Option<Instant>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl State {
    pub(crate) fn allow(&self, permission: &str) -> Result<(), String> {
        if self.permissions.iter().any(|p| p == permission) { Ok(()) } else { Err(format!("denied: the manifest lacks the `{permission}` permission")) }
    }

    pub(crate) fn timeout(&self) -> Duration {
        let left = self.deadline.map_or(Duration::MAX, |d| d.saturating_duration_since(Instant::now()).saturating_sub(Duration::from_secs(1)));
        left.clamp(Duration::from_millis(100), Duration::from_secs(30))
    }

    pub(crate) async fn api_token(&mut self) -> Result<String, String> {
        if let Some(token) = &self.caller.token {
            return Ok(token.clone());
        }
        self.allow("admin")?;
        let extensions = laravel::resolve::<Extensions>().await.map_err(|e| e.to_string())?;
        let known = extensions.admin_tokens.lock().unwrap().get(&*self.id).cloned();
        // A session the administrator revoked is gone: a new one is issued.
        if let Some((device, token)) = known
            && Device::query().filter(Device::id.eq(device)).exists().await.map_err(|e| e.to_string())?
        {
            return Ok(token);
        }
        let admin = User::first_where(User::is_admin.eq(true)).await.map_err(|e| e.to_string())?.ok_or("no administrator")?;
        let device = format!("larafin-extension-{}", self.id);
        let (device, token) = larafin_accounts::issue_token(&admin, &device, &self.name, "larafin extension", env!("CARGO_PKG_VERSION")).await.map_err(|e| e.to_string())?;
        extensions.admin_tokens.lock().unwrap().insert(self.id.to_string(), (device.id, token.clone()));
        Ok(token)
    }
}

impl larafin::extension::types::Host for State {}

impl State {
    /// The extension's id keeps its entries apart from larafin's and the other extensions'.
    pub(crate) fn cache_key(&self, key: &str) -> String {
        format!("extension:{}:{key}", self.id)
    }
}
