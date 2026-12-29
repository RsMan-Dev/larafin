//! The instances of an extension: the pool that keeps them and the budget of their use, the lease a call holds, and the hooks it calls.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use wasmtime::component::{Component, ComponentExportIndex, ComponentNamedList, Instance, Lift, Lower, ResourceTable};
use wasmtime::{Store, StoreLimitsBuilder};

use crate::bindings::ExtensionPre;
use crate::bindings::larafin::extension::types::{Event, PlaybackDecision, RemoteImage, Request, Response, Segment, SubtitleFile, SubtitleInfo};

use super::engine::{ENGINE, LINKER, TICK, wasi_context};
use super::state::{Caller, State, Texts};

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
    budget: Arc<Budget>,
}

/// An instance, its store and how many calls it has served.
pub(crate) type Warm = (Store<State>, Instance, u32);

/// Idle instances kept by all extensions together.
pub(crate) const MAX_TOTAL: usize = 64;

/// What the instances of every extension share: how many are idle, and Greedy-Dual's clock. Each server holds it, since an
/// instance gives its count back in `Drop`, which cannot await the service that owns it.
#[derive(Default)]
pub struct Budget {
    /// Idle instances kept by all extensions together.
    pub(crate) idle_total: AtomicUsize,
    /// Greedy-Dual's clock: the priority of the last instance given up, so usage ages only when instances move.
    pub(crate) clock: AtomicU64,
}

/// The sliding window of recent calls, in seconds.
pub(crate) const SECONDS: usize = 10;

/// A static: the origin of the call counts, fixed on first use and never changed after; `count` reads it on every call.
pub(crate) static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// What instantiating may take: an extension's start-up code runs then.
pub(crate) const PREPARE: Duration = Duration::from_secs(5);

/// Calls an instance serves before it is replaced: a leak in the extension cannot grow for ever.
pub(crate) const MAX_USES: u32 = 10_000;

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

/// The component `bytes` compile to, kept by their hash: compiling is most of a load, and a reload of the folders finds
/// most extensions as they were. A static: the same bytes always give the same component, whichever application asks.
fn compiled(bytes: &[u8]) -> wasmtime::Result<Component> {
    static COMPILED: LazyLock<Mutex<HashMap<[u8; 32], Component>>> = LazyLock::new(Default::default);
    let hash = <[u8; 32]>::from(Sha256::digest(bytes));
    if let Some(known) = COMPILED.lock().unwrap().get(&hash) {
        return Ok(known.clone());
    }
    let component = Component::new(&ENGINE, bytes)?;
    COMPILED.lock().unwrap().insert(hash, component.clone());
    Ok(component)
}

impl Server {
    /// A server with a budget of its own: the application's servers share the one `Extensions` holds, see `compile_sharing`.
    pub async fn compile(path: PathBuf, manifest: &crate::extensions::Manifest, texts: Arc<Texts>) -> Result<Self, String> {
        Self::compile_sharing(path, manifest, texts, Arc::default()).await
    }

    pub(crate) async fn compile_sharing(path: PathBuf, manifest: &crate::extensions::Manifest, texts: Arc<Texts>, budget: Arc<Budget>) -> Result<Self, String> {
        let (id, name, permissions) = (manifest.id.as_str().into(), manifest.name.as_str().into(), manifest.permissions.as_slice().into());
        let compiled = tokio::task::spawn_blocking(move || -> wasmtime::Result<Shared> {
            let component = compiled(&std::fs::read(&path)?)?;
            // `ExtensionPre` still checks every hook's type once, at load.
            let hooks = component.get_export_index(None, "larafin:extension/hooks@1.0.0").ok_or_else(|| wasmtime::format_err!("no hooks"))?;
            let pre = ExtensionPre::new(LINKER.instantiate_pre(&component)?)?;
            let (busy, peak, seconds, second, priority) = Default::default();
            Ok(Shared { pre, hooks, id, name, permissions, texts, idle: Mutex::default(), busy, peak, seconds, second, cost: 1, priority, refilling: false.into(), made: 0.into(), budget })
        });
        let mut shared = compiled.await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
        // One instance ready from the start, past the shared cap: every extension keeps one.
        let started = Instant::now();
        let first = shared.prepare().await.map_err(|e| format!("{e:#}"))?;
        shared.cost = started.elapsed().as_micros().max(1) as u64;
        shared.idle.lock().unwrap().push(first);
        shared.budget.idle_total.fetch_add(1, Relaxed);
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
        self.priority.store(self.budget.clock.load(Relaxed).saturating_add(recent.saturating_mul(self.cost)), Relaxed);
    }

    /// Instances it keeps, idle and busy together: its peak and one more ready.
    fn target(&self) -> usize {
        (self.peak.load(Relaxed) + 1).min(MAX_TOTAL)
    }

    fn take(&self) -> Option<Warm> {
        let warm = self.idle.lock().unwrap().pop();
        if warm.is_some() {
            self.budget.idle_total.fetch_sub(1, Relaxed);
        }
        warm
    }

    fn put(&self, warm: Warm) {
        if self.idle.lock().unwrap().len() + self.busy.load(Relaxed) < self.target() && self.room() {
            self.idle.lock().unwrap().push(warm);
            self.budget.idle_total.fetch_add(1, Relaxed);
        }
    }

    /// A place under the shared cap; once full, taken from the lowest priority below its own that keeps one.
    fn room(&self) -> bool {
        if self.budget.idle_total.load(Relaxed) < MAX_TOTAL {
            return true;
        }
        let mine = self.priority.load(Relaxed);
        let others = crate::extensions::all().into_iter().filter_map(|e| e.server.as_ref().map(|s| s.0.clone()));
        let lowest = others.filter(|s| s.idle.lock().unwrap().len() > 1).map(|s| (s.priority.load(Relaxed), s)).filter(|(low, _)| *low < mine).min_by_key(|(low, _)| *low);
        let Some((low, victim)) = lowest else { return false };
        self.budget.clock.fetch_max(low, Relaxed);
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
                shared.budget.idle_total.fetch_add(1, Relaxed);
            }
            shared.refilling.store(false, Relaxed);
        });
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.budget.idle_total.fetch_sub(self.idle.get_mut().unwrap().len(), Relaxed);
    }
}
