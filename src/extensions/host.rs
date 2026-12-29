//! The WebAssembly side: one engine, one fresh instance per call (no state lives between calls but
//! the extension's store), a wall-clock budget per call, and the host functions of `wit/extension.wit`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};

use laravel::db;
use laravel::model::create;
use laravel::http::client;
use laravel::prelude::*;
use laravel::str::Uuid;
use larafin_sockets::Sockets;
use wasmtime::component::{Component, ComponentExportIndex, ComponentNamedList, HasSelf, Instance, Lift, Linker, Lower, ResourceTable};
use wasmtime::{Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use larafin_settings::Transcoding;
use crate::jellyfin::media_stream::video_color_range;
use crate::models::{Device, Item, MediaSegment, User, media_file};

wasmtime::component::bindgen!({
    path: "wit",
    world: "extension",
    imports: { default: async },
    exports: { default: async },
});

pub use larafin::extension::types::{Event, EventKind, Frame, LogLevel, Mail, PlaybackDecision, RemoteImage, Request, Response, Segment, SegmentKind, SubtitleFile, SubtitleInfo};

const TICK: Duration = Duration::from_millis(10);

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut pool = PoolingAllocationConfig::default();
    pool.max_memory_size(512 << 20).total_component_instances(1000).total_core_instances(4000).total_memories(2000).total_tables(2000);
    // A slot is still wiped between calls; these reset its dirty pages in place instead of unmapping them each time.
    pool.linear_memory_keep_resident(1 << 20).table_keep_resident(64 << 10).decommit_batch_size(32).pagemap_scan(wasmtime::Enabled::Auto);
    let mut config = Config::new();
    config.epoch_interruption(true);
    config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
    let engine = Engine::new(&config).expect("the wasmtime engine starts");
    let ticking = engine.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            ticking.increment_epoch();
        }
    });
    engine
});

static LINKER: LazyLock<Linker<State>> = LazyLock::new(|| {
    let mut linker = Linker::new(&ENGINE);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI links");
    Extension::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("the host links");
    linker
});

/// Sessions (device row, token) of the administrator account an extension with `admin` uses outside a user's request.
static ADMIN_TOKENS: LazyLock<Mutex<HashMap<String, (i64, String)>>> = LazyLock::new(Default::default);
/// The application's router: `api` calls it in process instead of over HTTP.
static ROUTER: RwLock<Option<axum::Router>> = RwLock::new(None);
/// Marks a request the router answers in process.
#[derive(Clone, Copy)]
pub struct InProcess;

/// Applies a layer to the requests from outside only: an extension's call in process skips it.
#[derive(Clone)]
pub struct UnlessInProcess<L>(pub L);

type Answering<S> = tower::util::MapResponse<S, fn(<S as tower::Service<axum::extract::Request>>::Response) -> axum::response::Response>;

impl<S: Clone, L: tower::Layer<S>> tower::Layer<S> for UnlessInProcess<L>
where
    S: tower::Service<axum::extract::Request>,
    L::Service: tower::Service<axum::extract::Request>,
    <S as tower::Service<axum::extract::Request>>::Response: axum::response::IntoResponse,
    <L::Service as tower::Service<axum::extract::Request>>::Response: axum::response::IntoResponse,
{
    type Service = Skipping<L::Service, S>;

    fn layer(&self, inner: S) -> Self::Service {
        use tower::ServiceExt;
        let layered = self.0.layer(inner.clone()).map_response(axum::response::IntoResponse::into_response as fn(_) -> _);
        Skipping { layered, inner: inner.map_response(axum::response::IntoResponse::into_response as fn(_) -> _) }
    }
}

#[derive(Clone)]
pub struct Skipping<W: tower::Service<axum::extract::Request>, S: tower::Service<axum::extract::Request>> {
    layered: Answering<W>,
    inner: Answering<S>,
}

impl<W, S> tower::Service<axum::extract::Request> for Skipping<W, S>
where
    W: tower::Service<axum::extract::Request> + Clone,
    S: tower::Service<axum::extract::Request, Error = W::Error> + Clone,
{
    type Response = axum::response::Response;
    type Error = W::Error;
    type Future = Branch<tower::util::Oneshot<Answering<W>, axum::extract::Request>, tower::util::Oneshot<Answering<S>, axum::extract::Request>>;

    fn poll_ready(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<(), Self::Error>> {
        // each call readies its own clone
        std::task::Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: axum::extract::Request) -> Self::Future {
        use tower::ServiceExt;
        if request.extensions().get::<InProcess>().is_some() {
            Branch::Inner { future: self.inner.clone().oneshot(request) }
        } else {
            Branch::Layered { future: self.layered.clone().oneshot(request) }
        }
    }
}

pin_project_lite::pin_project! {
    #[project = BranchProj]
    pub enum Branch<A, B> {
        Layered { #[pin] future: A },
        Inner { #[pin] future: B },
    }
}

impl<A: std::future::Future, B: std::future::Future<Output = A::Output>> std::future::Future for Branch<A, B> {
    type Output = A::Output;

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<A::Output> {
        match self.project() {
            BranchProj::Layered { future } => future.poll(cx),
            BranchProj::Inner { future } => future.poll(cx),
        }
    }
}

/// Marks a request the router answers for an extension: the extension's own route already applied the network's
/// middleware and limits, and the call keeps its own deadline.
pub fn in_process_marks<B>(request: &mut http::Request<B>) {
    use laravel::http::middleware::{LimitBody, LimitUploads, Timeout};
    let extensions = request.extensions_mut();
    extensions.insert(InProcess);
    extensions.insert(LimitBody::none());
    extensions.insert(LimitUploads::none());
    extensions.insert(Timeout::none());
}

pub fn route_in_process(router: axum::Router) {
    *ROUTER.write().unwrap() = Some(router);
}
/// Frames one `frames` call returns at most: 72 bytes each.
const MAX_FRAMES: f64 = 100_000.0;
/// Audio one `audio_fingerprint` call covers at most: an hour, far above an intro or credits search.
const MAX_AUDIO_SECONDS: f64 = 3_600.0;

/// A compiled component, ready to instantiate, and its instances waiting for a call.
#[derive(Clone)]
pub struct Server(Arc<Shared>);

struct Shared {
    pre: ExtensionPre<State>,
    hooks: ComponentExportIndex,
    /// Shared by every call's state instead of copied into each.
    id: Arc<str>,
    name: Arc<str>,
    permissions: Arc<[String]>,
    texts: Arc<Texts>,
    /// Instances whose last call ended well, kept for the next calls instead of instantiating each time.
    idle: Mutex<Vec<Warm>>,
    /// Calls running now, and the most at once since start: the instances it keeps ready at rest.
    busy: AtomicUsize,
    peak: AtomicUsize,
    /// Calls per second over the last `SECONDS`, `second` the last one counted.
    seconds: [AtomicU32; SECONDS],
    second: AtomicU64,
    /// What instantiating it took at load, in microseconds.
    cost: u64,
    /// Greedy-Dual: the clock at its last call plus its recent calls times its cost; the lowest gives its idle instances up.
    priority: AtomicU64,
    refilling: AtomicBool,
    made: AtomicUsize,
}

/// An instance, its store and how many calls it has served.
type Warm = (Store<State>, Instance, u32);

/// Idle instances kept by all extensions together.
const MAX_TOTAL: usize = 64;
static IDLE_TOTAL: AtomicUsize = AtomicUsize::new(0);
/// The sliding window of recent calls, in seconds.
const SECONDS: usize = 10;
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// Greedy-Dual's clock: the priority of the last instance given up, so usage ages only when instances move.
static CLOCK: AtomicU64 = AtomicU64::new(0);
/// What instantiating may take: an extension's start-up code runs then.
const PREPARE: Duration = Duration::from_secs(5);
/// Calls an instance serves before it is replaced: a leak in the extension cannot grow for ever.
const MAX_USES: u32 = 10_000;

/// An instance lent to one call: back to its extension's idle instances only when the call ended well.
pub struct Lease<'a> {
    server: &'a Server,
    warm: Option<Warm>,
    healthy: bool,
}

impl Lease<'_> {
    /// Looks up the one hook called: the generated bindings type-check all fourteen at each instantiation.
    async fn call<P, R>(&mut self, name: &str, params: P) -> wasmtime::Result<R>
    where
        P: ComponentNamedList + Lower + Send + Sync,
        R: ComponentNamedList + Lift + Send + Sync + 'static,
    {
        let (store, instance, _) = self.warm.as_mut().expect("a lease holds its instance until called");
        let index = instance.get_export_index(&mut *store, Some(&self.server.0.hooks), name).ok_or_else(|| wasmtime::format_err!("no hook `{name}`"))?;
        let answer = instance.get_typed_func::<P, R>(&mut *store, index)?.call_async(&mut *store, params).await;
        self.healthy = answer.is_ok();
        answer
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let shared = &self.server.0;
        shared.busy.fetch_sub(1, Relaxed);
        // A trap, an overrun (the call's future dropped mid-way) or a resource left open: the instance is not lent again.
        if let Some((mut store, instance, uses)) = self.warm.take()
            && self.healthy
            && uses < MAX_USES
            && store.data().table.is_empty()
        {
            let state = store.data_mut();
            state.caller = Caller::default();
            state.deadline = None;
            shared.put((store, instance, uses));
        }
        shared.refill();
    }
}

/// One typed method per hook called, with the generated bindings' signatures.
macro_rules! hooks {
    ($($method:ident $name:literal ($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
        impl Lease<'_> {
            $(pub async fn $method(&mut self, $($arg: $ty),*) -> wasmtime::Result<$ret> {
                self.call::<_, ($ret,)>($name, ($($arg,)*)).await.map(|(r,)| r)
            })*

            pub async fn call_on_event(&mut self, event: &Event) -> wasmtime::Result<()> {
                self.call::<_, ()>("on-event", (event,)).await
            }
        }
    };
}

hooks! {
    call_handle "handle" (request: &Request) -> Response;
    call_run_task "run-task" (name: &str) -> Result<(), String>;
    call_detect_segments "detect-segments" (item: &str) -> Result<Vec<Segment>, String>;
    call_item_metadata "item-metadata" (item: &str) -> Result<Option<String>, String>;
    call_item_images "item-images" (item: &str) -> Result<Vec<RemoteImage>, String>;
    call_find_lyrics "find-lyrics" (item: &str) -> Result<Option<String>, String>;
    call_search_subtitles "search-subtitles" (item: &str, language: &str) -> Result<Vec<SubtitleInfo>, String>;
    call_fetch_subtitle "fetch-subtitle" (id: &str) -> Result<SubtitleFile, String>;
    call_check_password "check-password" (name: &str, password: &str) -> Result<Option<bool>, String>;
    call_playback_start "playback-start" (item: &str, user: &str, device: Option<&str>) -> PlaybackDecision;
    call_intros "intros" (item: &str, user: &str) -> Result<Vec<String>, String>;
}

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

pub struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    id: Arc<str>,
    name: Arc<str>,
    permissions: Arc<[String]>,
    texts: Arc<Texts>,
    caller: Caller,
    /// When a budgeted call is cut off: its requests give up a second before.
    deadline: Option<Instant>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl Server {
    pub async fn compile(path: PathBuf, manifest: &super::Manifest, texts: Arc<Texts>) -> Result<Self, String> {
        let (id, name, permissions) = (manifest.id.as_str().into(), manifest.name.as_str().into(), manifest.permissions.as_slice().into());
        let compiled = tokio::task::spawn_blocking(move || -> wasmtime::Result<Shared> {
            let component = Component::from_file(&ENGINE, &path)?;
            // `ExtensionPre` still checks every hook's type once, at load.
            let hooks = component.get_export_index(None, "larafin:extension/hooks@1.0.0").ok_or_else(|| wasmtime::format_err!("no hooks"))?;
            let pre = ExtensionPre::new(LINKER.instantiate_pre(&component)?)?;
            let (busy, peak, seconds, second, priority) = Default::default();
            Ok(Shared { pre, hooks, id, name, permissions, texts, idle: Mutex::default(), busy, peak, seconds, second, cost: 1, priority, refilling: false.into(), made: 0.into() })
        });
        let mut shared = compiled.await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
        // One instance ready from the start, past the shared cap: every extension keeps one.
        let started = Instant::now();
        let first = shared.prepare().await.map_err(|e| format!("{e:#}"))?;
        shared.cost = started.elapsed().as_micros().max(1) as u64;
        shared.idle.lock().unwrap().push(first);
        IDLE_TOTAL.fetch_add(1, Relaxed);
        Ok(Server(Arc::new(shared)))
    }

    /// An idle instance, or else a new one; `budget` is the deadline of the call's requests, the caller bounds the call itself.
    pub async fn instance(&self, caller: Caller, budget: Option<Duration>) -> wasmtime::Result<Lease<'_>> {
        let shared = &self.0;
        shared.count();
        // Counted busy from here: the lease gives it back even when instantiating fails.
        let mut lease = Lease { server: self, warm: None, healthy: false };
        let (mut store, instance, uses) = match shared.take() {
            Some(warm) => warm,
            None => shared.prepare().await?,
        };
        shared.refill();
        let state = store.data_mut();
        state.caller = caller;
        state.deadline = budget.map(|b| Instant::now() + b);
        // Yields to the runtime, so the caller's `within` or `supervise` drops the call; a fixed trap would cut a stream.
        store.epoch_deadline_async_yield_and_update(1);
        lease.warm = Some((store, instance, uses + 1));
        Ok(lease)
    }

    /// Instances waiting for a call.
    pub fn idle(&self) -> usize {
        self.0.idle.lock().unwrap().len()
    }

    /// Instances made since it loaded.
    pub fn instantiated(&self) -> usize {
        self.0.made.load(Relaxed)
    }
}

impl Shared {
    fn store(&self) -> Store<State> {
        let state = State {
            wasi: wasi_context(&self.permissions),
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(512 << 20).instances(4).build(),
            id: self.id.clone(),
            name: self.name.clone(),
            permissions: self.permissions.clone(),
            texts: self.texts.clone(),
            caller: Caller::default(),
            deadline: None,
        };
        let mut store = Store::new(&ENGINE, state);
        store.limiter(|state| &mut state.limits);
        store
    }

    async fn prepare(&self) -> wasmtime::Result<Warm> {
        let mut store = self.store();
        store.set_epoch_deadline((PREPARE.as_millis() / TICK.as_millis()) as u64);
        store.epoch_deadline_trap();
        let instance = self.pre.instance_pre().instantiate_async(&mut store).await?;
        self.made.fetch_add(1, Relaxed);
        Ok((store, instance, 0))
    }

    /// Counts a call in its second, emptying the seconds skipped since the last one, and raises its priority.
    fn count(&self) {
        let now = START.elapsed().as_secs();
        let last = self.second.fetch_max(now, Relaxed);
        for skipped in (last + 1..=now).rev().take(SECONDS) {
            self.seconds[skipped as usize % SECONDS].store(0, Relaxed);
        }
        self.seconds[now as usize % SECONDS].fetch_add(1, Relaxed);
        let busy = self.busy.fetch_add(1, Relaxed) + 1;
        self.peak.fetch_max(busy, Relaxed);
        let recent: u64 = self.seconds.iter().map(|n| u64::from(n.load(Relaxed))).sum();
        self.priority.store(CLOCK.load(Relaxed).saturating_add(recent.saturating_mul(self.cost)), Relaxed);
    }

    /// Instances it keeps, idle and busy together: its peak and one more ready.
    fn target(&self) -> usize {
        (self.peak.load(Relaxed) + 1).min(MAX_TOTAL)
    }

    fn take(&self) -> Option<Warm> {
        let warm = self.idle.lock().unwrap().pop();
        if warm.is_some() {
            IDLE_TOTAL.fetch_sub(1, Relaxed);
        }
        warm
    }

    fn put(&self, warm: Warm) {
        if self.idle.lock().unwrap().len() + self.busy.load(Relaxed) < self.target() && self.room() {
            self.idle.lock().unwrap().push(warm);
            IDLE_TOTAL.fetch_add(1, Relaxed);
        }
    }

    /// A place under the shared cap; once full, taken from the lowest priority below its own that keeps one.
    fn room(&self) -> bool {
        if IDLE_TOTAL.load(Relaxed) < MAX_TOTAL {
            return true;
        }
        let mine = self.priority.load(Relaxed);
        let others = super::all().into_iter().filter_map(|e| e.server.as_ref().map(|s| s.0.clone()));
        let lowest = others.filter(|s| s.idle.lock().unwrap().len() > 1).map(|s| (s.priority.load(Relaxed), s)).filter(|(low, _)| *low < mine).min_by_key(|(low, _)| *low);
        let Some((low, victim)) = lowest else { return false };
        CLOCK.fetch_max(low, Relaxed);
        victim.take().is_some()
    }

    /// Prepares, off the call, the instances its usage asks for.
    fn refill(self: &Arc<Self>) {
        if self.idle.lock().unwrap().len() + self.busy.load(Relaxed) >= self.target() || self.refilling.swap(true, Relaxed) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return self.refilling.store(false, Relaxed) };
        let shared = self.clone();
        runtime.spawn(async move {
            while shared.idle.lock().unwrap().len() + shared.busy.load(Relaxed) < shared.target() && shared.room() {
                let Ok(warm) = shared.prepare().await else { break };
                shared.idle.lock().unwrap().push(warm);
                IDLE_TOTAL.fetch_add(1, Relaxed);
            }
            shared.refilling.store(false, Relaxed);
        });
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        IDLE_TOTAL.fetch_sub(self.idle.get_mut().unwrap().len(), Relaxed);
    }
}

/// Permission `network`: TCP and UDP sockets and name lookups, for protocols other than HTTP (LDAP...).
fn wasi_context(permissions: &[String]) -> WasiCtx {
    let mut builder = WasiCtx::builder();
    if permissions.iter().any(|p| p == "network") {
        builder.inherit_network().allow_ip_name_lookup(true);
    }
    builder.build()
}

impl State {
    fn allow(&self, permission: &str) -> Result<(), String> {
        if self.permissions.iter().any(|p| p == permission) { Ok(()) } else { Err(format!("denied: the manifest lacks the `{permission}` permission")) }
    }

    fn timeout(&self) -> Duration {
        let left = self.deadline.map_or(Duration::MAX, |d| d.saturating_duration_since(Instant::now()).saturating_sub(Duration::from_secs(1)));
        left.clamp(Duration::from_millis(100), Duration::from_secs(30))
    }

    async fn api_token(&mut self) -> Result<String, String> {
        if let Some(token) = &self.caller.token {
            return Ok(token.clone());
        }
        self.allow("admin")?;
        let known = ADMIN_TOKENS.lock().unwrap().get(&*self.id).cloned();
        // A session the administrator revoked is gone: a new one is issued.
        if let Some((device, token)) = known
            && Device::query().filter(Device::id.eq(device)).exists().await.map_err(|e| e.to_string())?
        {
            return Ok(token);
        }
        let admin = User::first_where(User::is_admin.eq(true)).await.map_err(|e| e.to_string())?.ok_or("no administrator")?;
        let device = format!("larafin-extension-{}", self.id);
        let (device, token) = crate::jellyfin::api::users::issue_token(&admin, &device, &self.name, "larafin extension", env!("CARGO_PKG_VERSION")).await.map_err(|e| e.to_string())?;
        ADMIN_TOKENS.lock().unwrap().insert(self.id.to_string(), (device.id, token.clone()));
        Ok(token)
    }
}

impl larafin::extension::types::Host for State {}

impl State {
    /// The extension's id keeps its entries apart from larafin's and the other extensions'.
    fn cache_key(&self, key: &str) -> String {
        format!("extension:{}:{key}", self.id)
    }
}

impl larafin::extension::host::Host for State {
    async fn log(&mut self, level: LogLevel, message: String) {
        let id = &*self.id;
        match level {
            LogLevel::Debug => tracing::debug!(extension = id, "{message}"),
            LogLevel::Info => tracing::info!(extension = id, "{message}"),
            LogLevel::Warn => tracing::warn!(extension = id, "{message}"),
            LogLevel::Error => tracing::error!(extension = id, "{message}"),
        }
    }

    async fn utc_offset(&mut self) -> i32 {
        laravel::now().with_time_zone(laravel::time::tz::TimeZone::system()).offset().seconds()
    }

    async fn settings(&mut self) -> String {
        let merged = super::host_settings(&self.id).await.unwrap_or_default();
        serde_json::to_string(&merged).unwrap_or_else(|_| "{}".into())
    }

    async fn get(&mut self, key: String) -> Option<Vec<u8>> {
        if key.starts_with(':') { None } else { super::value(&self.id, &key).await.ok().flatten() }
    }

    async fn set(&mut self, key: String, value: Vec<u8>) {
        if !key.starts_with(':') {
            drop(super::put(&self.id, &key, value).await);
        }
    }

    async fn delete(&mut self, key: String) {
        if !key.starts_with(':') {
            drop(super::forget(&self.id, &key).await);
        }
    }

    async fn keys(&mut self, prefix: String) -> Vec<String> {
        let keys = super::keys(&self.id, &prefix).await.unwrap_or_default();
        // The database may match without case: only the exact prefix counts.
        keys.into_iter().filter(|k| k.starts_with(&prefix) && !k.starts_with(':')).collect()
    }

    async fn cache_get(&mut self, key: String) -> Option<String> {
        laravel::cache::get(&self.cache_key(&key)).await.ok().flatten()
    }

    async fn cache_put(&mut self, key: String, value: String, seconds: u32) {
        drop(laravel::cache::put(&self.cache_key(&key), value, i64::from(seconds).seconds()).await);
    }

    async fn cache_forget(&mut self, key: String) {
        drop(laravel::cache::forget(&self.cache_key(&key)).await);
    }

    async fn cache_add(&mut self, key: String, value: String, seconds: u32) -> bool {
        laravel::cache::add(&self.cache_key(&key), value, i64::from(seconds).seconds()).await.unwrap_or(false)
    }

    async fn cache_increment(&mut self, key: String, by: i64, seconds: u32) -> i64 {
        laravel::cache::increment_or_add(&self.cache_key(&key), by, i64::from(seconds).seconds()).await.unwrap_or(0)
    }

    async fn lock(&mut self, name: String, seconds: u32) -> Option<String> {
        let lock = laravel::cache::lock(&self.cache_key(&name), i64::from(seconds).seconds()).ok()?;
        match lock.acquire().await {
            Ok(true) => Some(lock.owner().to_owned()),
            _ => None,
        }
    }

    async fn unlock(&mut self, name: String, owner: String) {
        if let Ok(lock) = laravel::cache::restore_lock(&self.cache_key(&name), &owner) {
            drop(lock.release().await);
        }
    }

    async fn throttle(&mut self, key: String, max: u32, seconds: u32) -> Option<u32> {
        let limit = laravel::rate_limit::Limit::per(max.max(1), i64::from(seconds.max(1)).seconds());
        match laravel::rate_limit::attempt(&self.cache_key(&key), limit).await {
            Ok(Err(refused)) => Some(refused.retry_after().as_secs_f64().ceil().max(1.0) as u32),
            _ => None,
        }
    }

    async fn wait_turn(&mut self, key: String, max: u32, seconds: u32, within: u32) -> bool {
        let limit = laravel::rate_limit::Limit::per(max.max(1), i64::from(seconds.max(1)).seconds());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(within.into());
        loop {
            let wait = match laravel::rate_limit::attempt(&self.cache_key(&key), limit).await {
                Ok(Err(refused)) => Duration::from_secs_f64(refused.retry_after().as_secs_f64()).max(Duration::from_millis(50)),
                // a cache that fails does not hold the extension back: the API's own refusal still stops it
                _ => return true,
            };
            if tokio::time::Instant::now() + wait > deadline {
                return false;
            }
            tokio::time::sleep(wait).await;
        }
    }

    async fn authenticated_user(&mut self) -> Option<larafin::extension::types::Account> {
        let (id, name, is_admin) = self.caller.me.clone()?;
        Some(larafin::extension::types::Account { id: id.simple().to_string(), name, is_admin })
    }

    async fn user(&mut self, id: String) -> Option<larafin::extension::types::Account> {
        // other users' names and roles: the same permission as `/Users` through `api`
        self.allow("api").ok()?;
        let uuid = Uuid::parse_str(&id).ok()?;
        // the caller is already loaded by authentication: no query for them
        if let Some((me, name, is_admin)) = self.caller.me.clone().filter(|(me, ..)| *me == uuid) {
            return Some(larafin::extension::types::Account { id: me.simple().to_string(), name, is_admin });
        }
        let user = User::find(uuid).await.ok().flatten()?;
        Some(larafin::extension::types::Account { id: uuid.simple().to_string(), name: user.name, is_admin: user.is_admin })
    }

    async fn values(&mut self, prefix: String) -> Vec<(String, Vec<u8>)> {
        let values = super::values(&self.id, &prefix).await.unwrap_or_default();
        values.into_iter().filter(|(k, _)| k.starts_with(&prefix) && !k.starts_with(':')).collect()
    }

    async fn increment(&mut self, key: String, by: i64) -> i64 {
        if key.starts_with(':') {
            return 0;
        }
        let Ok(lock) = laravel::cache::lock(&self.cache_key(&format!("kv:{key}")), 10.seconds()) else { return 0 };
        let id = self.id.clone();
        lock.block(10.seconds())
            .get(|| async move {
                let current = super::value(&id, &key).await?.and_then(|v| std::str::from_utf8(&v).ok()?.parse::<i64>().ok()).unwrap_or(0);
                let next = current.saturating_add(by);
                super::put(&id, &key, next.to_string().into_bytes()).await?;
                Ok(next)
            })
            .await
            .unwrap_or(0)
    }

    async fn fetch(&mut self, request: Request) -> Result<Response, String> {
        self.allow("http")?;
        let url = if request.query.is_empty() { request.path.clone() } else { format!("{}?{}", request.path, request.query) };
        send(url, request, self.timeout()).await
    }

    async fn api(&mut self, request: Request) -> Result<Response, String> {
        self.allow("api")?;
        let token = self.api_token().await?;
        let mut request = request;
        request.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
        request.headers.push(("Authorization".into(), format!("MediaBrowser Token=\"{token}\"")));
        let wants = wants_msgpack(&request);
        let timeout = self.timeout();
        let router = ROUTER.read().unwrap().clone();
        let answer = match router {
            Some(router) => in_process(router, request, timeout, self.caller.ip).await,
            None => {
                let config = laravel::config();
                let server = config.section::<laravel::config::server::Server>();
                let host = if server.host == "0.0.0.0" || server.host == "::" { "127.0.0.1" } else { server.host.as_str() };
                let path = request.path.trim_start_matches('/');
                let url = format!("http://{host}:{}/{path}{}{}", server.port, if request.query.is_empty() { "" } else { "?" }, request.query);
                send(url, request, timeout).await
            }
        };
        answer.map(|answer| if wants { to_msgpack(answer) } else { answer })
    }

    async fn frames(&mut self, item: String, start_seconds: f64, end_seconds: f64, rate: f64) -> Result<Vec<Frame>, String> {
        self.allow("media")?;
        if !(rate.is_finite() && rate > 0.0 && start_seconds.is_finite() && end_seconds.is_finite()) {
            return Err("the window and the rate must be finite, the rate above 0".into());
        }
        if (end_seconds - start_seconds) * rate > MAX_FRAMES {
            return Err(format!("more than {MAX_FRAMES} frames asked"));
        }
        let (_, file) = file_of(&item).await?;
        let filter = format!("fps={rate},scale=9:8:flags=area,format=gray");
        let raw = ffmpeg(start_seconds, end_seconds, &file, &["-an", "-sn", "-vf", &filter, "-f", "rawvideo", "-"]).await?;
        Ok(raw.as_chunks::<72>().0.iter().enumerate().map(|(i, pixels)| frame(start_seconds + i as f64 / rate, pixels)).collect())
    }

    async fn frame_strip(&mut self, item: String, step: f64, width: u32) -> Result<(Vec<u8>, u32), String> {
        self.allow("media")?;
        let (item, file) = file_of(&item).await?;
        let hdr = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video")).is_some_and(|v| video_color_range(v).0 == "HDR");
        let step = if step.is_finite() { step.max(1.0) } else { 10.0 };
        let seconds = f64::from(item.runtime_seconds.filter(|s| *s > 0).ok_or("the item has no duration")?);
        let width = width.clamp(32, 640) / 2 * 2;
        // A sheet of them stays under JPEG's 65 535 pixels a side.
        let count = ((seconds / step).ceil() as u32).clamp(1, 600_000 / width);
        // One concat entry per picture, read from its keyframe only: the whole video in one pass where decoding it all takes an hour.
        let path = file.to_string_lossy().replace('\'', r"'\''");
        if path.contains(['\n', '\r']) {
            return Err("the file's name breaks an ffmpeg list".into());
        }
        let list: String = (0..count)
            .map(|i| f64::from(i) * step)
            .map(|at| format!("file 'file:{path}'\ninpoint {at:.3}\noutpoint {:.3}\nduration {step}\n", at + 0.5))
            .collect();
        // A keyframe lies a little before its position: rounding puts it back in its own slot.
        let mut filter = format!("setpts={step}*round(PTS*TB/{step})/TB,fps=1/{step}:round=near,scale={width}:-2");
        if hdr {
            filter.push_str(",zscale=t=linear:npl=100,format=gbrpf32le,tonemap=hable:desat=0,zscale=p=bt709:t=bt709:m=bt709:r=tv");
        }
        // One picture a second for the encoder; AV1 keeps what neighbours share: about 170 KB an hour at 160 pixels.
        filter.push_str(",format=yuv420p,settb=1,setpts=N,fps=1");
        let args = ["-skip_frame", "nokey", "-f", "concat", "-safe", "0", "-protocol_whitelist", "file,pipe", "-i", "pipe:0", "-progress", "pipe:2", "-map", "0:v:0", "-an", "-sn", "-vf", &filter, "-frames:v", &count.to_string(), "-c:v", "libsvtav1", "-preset", "6", "-crf", "40", "-f", "webm", "-"];
        let done = run(args.iter().map(OsString::from).collect(), list.into_bytes()).await?;
        // The pictures made, not the ones asked for: the last position may lie past the video's end.
        let made = String::from_utf8_lossy(&done.stderr).lines().rev().find_map(|l| l.strip_prefix("frame=")?.trim().parse().ok()).unwrap_or(count);
        Ok((done.stdout, made))
    }

    async fn video_sheet(&mut self, video: Vec<u8>, count: u32, columns: u32) -> Result<Vec<u8>, String> {
        self.allow("media")?;
        let count = count.clamp(1, 10_000);
        let columns = columns.clamp(1, count);
        let tile = format!("tile={columns}x{}", count.div_ceil(columns));
        let args = ["-f", "webm", "-i", "pipe:0", "-vf", &tile, "-frames:v", "1", "-q:v", "6", "-f", "image2", "-c:v", "mjpeg", "-"];
        Ok(run(args.iter().map(OsString::from).collect(), video).await?.stdout)
    }

    async fn start_task(&mut self, name: String) -> Result<(), String> {
        let extension = super::get(&self.id).ok_or("the extension is not loaded")?;
        if !extension.manifest.tasks.iter().any(|t| t.name == name) {
            return Err(format!("no task `{name}` in the manifest"));
        }
        laravel::task::spawn(super::run_task(extension, name));
        Ok(())
    }

    async fn audio_fingerprint(&mut self, item: String, start_seconds: f64, end_seconds: f64) -> Result<Vec<u32>, String> {
        self.allow("media")?;
        if !(start_seconds.is_finite() && end_seconds.is_finite() && start_seconds >= 0.0 && end_seconds > start_seconds && end_seconds - start_seconds <= MAX_AUDIO_SECONDS) {
            return Err(format!("the window must start at 0 or later, end after it, and last at most {MAX_AUDIO_SECONDS} seconds"));
        }
        let (_, file) = file_of(&item).await?;
        fingerprint(start_seconds, end_seconds, &file).await
    }

    async fn save_segments(&mut self, item: String, segments: Vec<Segment>) {
        if self.allow("segments").is_err() {
            return;
        }
        let Ok(item) = Uuid::parse_str(&item) else { return };
        if let Err(error) = replace_segments(&self.id, item, &segments).await {
            tracing::error!(%error, extension = &*self.id, "segments not saved");
        }
    }

    async fn progress(&mut self, percent: f64) {
        if let Some(task) = &self.caller.task {
            drop(laravel::cache::put(&crate::jobs::task_work::progress_key(task), percent, 1.days()).await);
        }
    }

    async fn sign_in(&mut self, user: String) -> Result<(), String> {
        self.allow("auth")?;
        let slot = self.caller.sign_in.as_ref().ok_or("sign-in is only possible while answering a `login` request")?;
        let user = Uuid::parse_str(&user).map_err(|_| format!("`{user}` is not a user id"))?;
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(user);
        Ok(())
    }

    async fn notify(&mut self, user: Option<String>, data: String) {
        let message = Message { extension: &self.id, data };
        let sockets = match laravel::resolve::<Sockets>().await {
            Ok(sockets) => sockets,
            Err(error) => {
                tracing::error!(%error, extension = &*self.id, "message not sent");
                return;
            }
        };
        sockets.send_web(user.and_then(|u| Uuid::parse_str(&u).ok()), "ExtensionMessage", message);
    }

    async fn send_mail(&mut self, mail: Mail) -> Result<(), String> {
        if !self.permissions.iter().any(|p| p == "mail") {
            return Err("permission mail required".into());
        }
        if mail.to.is_empty() || mail.to.len() > 50 {
            return Err("an e-mail needs 1 to 50 recipients".into());
        }
        if let Some(bad) = mail.to.iter().find(|to| !valid_address(to)) {
            return Err(format!("`{bad}` is not an e-mail address"));
        }
        if mail.subject.is_empty() || mail.subject.chars().count() > 200 || mail.subject.contains(['\r', '\n']) {
            return Err("the subject is 1 to 200 characters on one line".into());
        }
        if mail.html.len() + mail.text.len() > 1 << 20 {
            return Err("the e-mail body is over 1 MB".into());
        }
        let config = laravel::config();
        if config.mail.mailers.get(&config.mail.default).is_none_or(|mailer| mailer.driver() == "log") {
            return Err("no mail transport configured".into());
        }
        let message = laravel::mail::Message::new().subject(mail.subject).html(mail.html).text(mail.text);
        // One message per recipient: no one sees the others' addresses. A failure doesn't stop the rest.
        let mut failed = Vec::new();
        for to in &mail.to {
            if let Err(e) = laravel::mail::to(to.as_str()).send(message.clone()).await {
                failed.push(e.to_string());
            }
        }
        match failed.first() {
            Some(e) => Err(format!("{} of {} e-mails failed: {e}", failed.len(), mail.to.len())),
            None => Ok(()),
        }
    }

    async fn translate(&mut self, key: String, params: Vec<(String, String)>, locale: Option<String>) -> String {
        let requested = locale.or_else(|| self.caller.locale.clone()).map(|tag| language(&tag));
        let mut text = requested.and_then(|lang| self.texts.get(&lang)?.get(&key).cloned());
        if text.is_none() {
            let default = language(&crate::jellyfin::resources::server_culture().await.unwrap_or_default());
            text = self.texts.get(&default).and_then(|texts| texts.get(&key)).cloned();
        }
        let mut text = text.unwrap_or(key);
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), &value);
        }
        text
    }

    async fn stream_open(&mut self, status: u16, headers: Vec<(String, String)>) -> Result<(), String> {
        // A `login` answer is read once the call ends, for the account it chose: it is never streamed.
        if self.caller.sign_in.is_some() {
            return Err("a sign-in answer is not streamed".into());
        }
        let port = self.caller.stream.clone().ok_or("no route is answering")?;
        let head = port.head.lock().unwrap().take().ok_or("the answer is streamed already")?;
        // Once streamed, the call has no budget but the gaps between its writes.
        self.deadline = None;
        *port.pace.lock().unwrap() = Pace::Idle(Instant::now());
        head.send((status, headers)).map_err(|_| "the request is gone".to_owned())
    }

    async fn body_write(&mut self, chunk: Vec<u8>) -> Result<(), String> {
        let port = self.caller.stream.clone().ok_or("no route is answering")?;
        if port.head.lock().unwrap().is_some() {
            return Err("open the stream first".into());
        }
        // A write waiting for a slow client is not idle: the gap is counted from when the chunk went out.
        *port.pace.lock().unwrap() = Pace::Sending;
        let sent = port.body.send(Ok(chunk)).await;
        *port.pace.lock().unwrap() = Pace::Idle(Instant::now());
        sent.map_err(|_| "the client has gone".into())
    }
}

/// The primary subtag of a language tag, lowercase: `fr` for `fr-FR`.
pub fn language(tag: &str) -> String {
    tag.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase()
}

/// One `@`, a local part and dotted domain labels, without spaces or brackets.
fn valid_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else { return false };
    let plain = |s: &str| !s.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"(),;:[]\\@".contains(c));
    !local.is_empty() && plain(local) && domain.contains('.') && domain.split('.').all(|label| !label.is_empty() && plain(label))
}

/// What the web client of an extension receives through the socket.
#[derive(serde::Serialize)]
#[serde(rename_all = "PascalCase")]
struct Message<'a> {
    extension: &'a str,
    data: String,
}

/// Whether the extension asked for MessagePack.
fn wants_msgpack(request: &Request) -> bool {
    request.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("accept") && v == "application/msgpack")
}

/// Headers an extension may not pass on: they would tell the router another client address than the one that connected.
fn forwarded(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "forwarded" | "x-real-ip" | "accept-encoding" | "host") || name.starts_with("x-forwarded-")
}

async fn in_process(router: axum::Router, request: Request, timeout: Duration, ip: Option<IpAddr>) -> Result<Response, String> {
    let method = http::Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
    let uri = format!("/{}{}{}", request.path.trim_start_matches('/'), if request.query.is_empty() { "" } else { "?" }, request.query);
    let mut builder = http::Request::builder().method(method).uri(uri);
    for (name, value) in request.headers.iter().filter(|(n, _)| !forwarded(n)) {
        builder = builder.header(name, value);
    }
    let mut sent = builder.body(axum::body::Body::from(request.body)).map_err(|e| e.to_string())?;
    sent.extensions_mut().insert(axum::extract::ConnectInfo(SocketAddr::new(ip.unwrap_or(Ipv4Addr::LOCALHOST.into()), 0)));
    in_process_marks(&mut sent);
    let call = tower::ServiceExt::oneshot(router, sent);
    let answer = tokio::time::timeout(timeout, call).await.map_err(|_| "the request timed out".to_owned())?.unwrap_or_else(|never| match never {});
    let status = answer.status().as_u16();
    let headers = answer.headers().iter().filter_map(|(n, v)| Some((n.as_str().to_owned(), v.to_str().ok()?.to_owned()))).collect();
    let body = axum::body::to_bytes(answer.into_body(), 64 << 20).await.map_err(|e| e.to_string())?.to_vec();
    Ok(Response { status, headers, body })
}

/// The JSON answer as MessagePack, for an extension that asked for it; it stays JSON when it does not transcode.
fn to_msgpack(mut answer: Response) -> Response {
    if !answer.headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("content-type") && v.starts_with("application/json")) {
        return answer;
    }
    let mut out = Vec::new();
    let transcoded = serde_transcode::transcode(&mut serde_json::Deserializer::from_slice(&answer.body), &mut rmp_serde::Serializer::new(&mut out).with_struct_map().with_human_readable());
    if transcoded.is_err() {
        return answer;
    }
    answer.body = out;
    answer.headers.retain(|(n, _)| !n.eq_ignore_ascii_case("content-length"));
    for (n, v) in &mut answer.headers {
        if n.eq_ignore_ascii_case("content-type") {
            *v = "application/msgpack".into();
        }
    }
    answer
}

async fn send(url: String, request: Request, timeout: Duration) -> Result<Response, String> {
    let method = http::Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
    let content_type = request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case("content-type")).map_or("application/octet-stream".to_owned(), |(_, v)| v.clone());
    // errors name only the origin: a webhook's path or query may hold its token
    let origin = url.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let mut pending = client::request(method, url).timeout(timeout);
    for (name, value) in request.headers.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("content-type")) {
        pending = pending.header(name, value);
    }
    if !request.body.is_empty() {
        pending = pending.body(request.body, content_type);
    }
    let answer = pending.send().await.map_err(|e| {
        match std::error::Error::source(&e) {
            _ if e.is_timeout() => format!("the request to {origin} timed out"),
            Some(reason) => format!("the request to {origin} failed: {reason}"),
            None => format!("the request to {origin} failed"),
        }
    })?;
    let headers = answer.headers().iter().filter_map(|(n, v)| Some((n.as_str().to_owned(), v.to_str().ok()?.to_owned()))).collect();
    Ok(Response { status: answer.status().as_u16(), headers, body: answer.bytes().to_vec() })
}

async fn file_of(item: &str) -> Result<(Item, PathBuf), String> {
    let id = Uuid::parse_str(item).map_err(|e| e.to_string())?;
    let item = Item::query().with(Item::media).find(id).await.map_err(|e| e.to_string())?.ok_or("no such item")?;
    let file = media_file(item.path.as_deref().ok_or("the item has no file")?).map_err(|e| e.to_string())?;
    Ok((item, file))
}

/// The fingerprint of the first audio stream between two positions. Chromaprint's own muxer (jellyfin-ffmpeg has it) does
/// the work, so no video is decoded. It resamples to the 11 025 Hz Chromaprint works at; each point is 4 096 / 3 samples.
async fn fingerprint(start: f64, end: f64, file: &std::path::Path) -> Result<Vec<u32>, String> {
    let raw = ffmpeg(start, end, file, &["-map", "0:a:0", "-vn", "-sn", "-ac", "1", "-ar", "11025", "-f", "chromaprint", "-fp_format", "raw", "-"]).await?;
    Ok(raw.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect())
}

async fn ffmpeg(start: f64, end: f64, file: &std::path::Path, output: &[&str]) -> Result<Vec<u8>, String> {
    let window = [String::from("-ss"), format!("{start:.3}"), String::from("-t"), format!("{:.3}", (end - start).max(0.0))];
    let mut args: Vec<OsString> = window.into_iter().map(OsString::from).collect();
    args.extend(larafin_disc::opening(file).iter().chain(&["-i"]).map(OsString::from));
    args.push(file.into());
    args.extend(output.iter().map(OsString::from));
    Ok(run(args, Vec::new()).await?.stdout)
}

/// ffmpeg with these arguments, `input` written to its standard input; what it wrote, when it succeeded.
async fn run(args: Vec<OsString>, input: Vec<u8>) -> Result<std::process::Output, String> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let program = laravel::config().section::<Transcoding>().ffmpeg.clone();
    let mut child = tokio::process::Command::new(program)
        .args(["-loglevel", "error"])
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    // Written while its output is read: ffmpeg blocks on a full pipe as soon as it writes before reading it all.
    // A write it cut short by ending early is no failure: its status says how it went.
    let write = async move { drop(stdin.write_all(&input).await) };
    let both = async { tokio::join!(write, child.wait_with_output()) };
    let ((), done) = tokio::time::timeout(Duration::from_secs(4 * 3600), both).await.map_err(|_| "ffmpeg ran for four hours")?;
    let done = done.map_err(|e| e.to_string())?;
    if !done.status.success() {
        let error = String::from_utf8_lossy(&done.stderr);
        let error = error.trim();
        return Err(error[error.floor_char_boundary(error.len().saturating_sub(2000))..].to_owned());
    }
    Ok(done)
}

/// dHash of a 9×8 grey frame: each bit says whether a pixel is darker than its right neighbour.
fn frame(seconds: f64, pixels: &[u8]) -> Frame {
    let mut hash = 0u64;
    for row in 0..8 {
        for col in 0..8 {
            let at = row * 9 + col;
            hash = hash << 1 | u64::from(pixels[at] < pixels[at + 1]);
        }
    }
    let luma = (pixels.iter().map(|&p| u32::from(p)).sum::<u32>() / pixels.len() as u32) as u8;
    Frame { seconds, hash, luma }
}

pub fn kind_name(kind: SegmentKind) -> &'static str {
    match kind {
        SegmentKind::Unknown => "Unknown",
        SegmentKind::Commercial => "Commercial",
        SegmentKind::Preview => "Preview",
        SegmentKind::Recap => "Recap",
        SegmentKind::Outro => "Outro",
        SegmentKind::Intro => "Intro",
    }
}

pub async fn replace_segments(extension: &str, item: Uuid, segments: &[Segment]) -> laravel::Result<()> {
    let ticks = |seconds: f64| (seconds * 10_000_000.0).round() as i64;
    let kept: Vec<(&'static str, i64, i64)> = segments.iter().filter(|s| s.end_seconds > s.start_seconds).map(|s| (kind_name(s.kind), ticks(s.start_seconds), ticks(s.end_seconds))).collect();
    let extension = extension.to_owned();
    db::transaction(async move |_| {
        MediaSegment::query().filter(MediaSegment::item_id.eq(item) & MediaSegment::extension.eq(extension.clone())).delete().await?;
        for (kind, start_ticks, end_ticks) in kept {
            create!(MediaSegment { item_id: item, extension: extension.clone(), kind: kind.to_owned(), start_ticks, end_ticks }).await?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use laravel::testing::prelude::*;

    fn app() -> Application {
        crate::testing::configure().create()
    }

    /// A clip of `expression` (ffmpeg's aevalsrc, of t in seconds) written as a WAV file.
    fn clip(path: &std::path::Path, expression: &str, seconds: u32) {
        let status = std::process::Command::new(&laravel::config().section::<super::Transcoding>().ffmpeg)
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("aevalsrc='{expression}':s=44100:d={seconds}"), "-ac", "2"])
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// Music that changes pitch every half second: the fingerprint has changing points to match, and no period to alias.
    const THEME: &str = "sin(2*PI*(220+9*floor(tau*2))*tau)*0.5";

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("larafin-fp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[laravel::test(app = app)]
    async fn a_clip_fingerprints_one_point_every_124_milliseconds() {
        let dir = dir("count");
        let file = dir.join("theme.wav");
        clip(&file, &THEME.replace("tau", "t"), 30);
        let points = super::fingerprint(0.0, 30.0, &file).await.unwrap();
        // 4 096 / 3 samples at 11 025 Hz, and about 21.5 points lost at the start (ffmpeg's muxer): 30 s make 221 points.
        let expected = 30.0 / (4096.0 / 3.0 / 11_025.0) - 21.5;
        assert!((points.len() as f64 - expected).abs() < 1.5, "{} points, expected about {expected}", points.len());
        assert!(points.iter().any(|&p| p != points[0]), "a tone has changing points");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[laravel::test(app = app)]
    async fn two_episodes_sharing_a_theme_agree_at_its_offset() {
        let dir = dir("offset");
        // Episode A: 10 s of other music, then the theme; episode B: 25 s of other music, then the same theme.
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        clip(&a, &format!("if(lt(t,10),sin(2*PI*330*t)*0.5,{})", THEME.replace("tau", "(t-10)")), 40);
        clip(&b, &format!("if(lt(t,25),sin(2*PI*550*t)*0.5,{})", THEME.replace("tau", "(t-25)")), 55);
        let fa = super::fingerprint(0.0, 40.0, &a).await.unwrap();
        let fb = super::fingerprint(0.0, 55.0, &b).await.unwrap();
        // The offset at which the most points agree within 6 bits, as the extension's matcher counts them.
        let agree = |shift: usize| (0..fa.len().min(fb.len() - shift)).filter(|&i| (fa[i] ^ fb[i + shift]).count_ones() <= 6).count();
        let (shift, count) = (0..fb.len()).map(|s| (s, agree(s))).max_by_key(|&(_, c)| c).unwrap();
        let seconds = shift as f64 * (4096.0 / 3.0 / 11_025.0);
        // The theme is 15 s later in B: found to within a second, on about the 240 points of its 30 s.
        assert!((seconds - 15.0).abs() < 1.0, "best offset {seconds} s with {count} points agreeing");
        assert!(count >= 150, "{count} points agree");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_frame_hash_compares_neighbours() {
        let mut pixels = [0u8; 72];
        for row in 0..8 {
            pixels[row * 9 + 8] = 255;
        }
        let frame = super::frame(1.0, &pixels);
        assert_eq!(frame.hash, 0x0101_0101_0101_0101);
        assert_eq!(frame.luma, 28);
    }
}
