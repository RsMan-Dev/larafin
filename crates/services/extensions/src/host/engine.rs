//! The one wasmtime engine every extension compiles on, the linker its host functions are added to, and the WASI context of a call.

use std::sync::LazyLock;
use std::time::Duration;

use wasmtime::component::{HasSelf, Linker};
use wasmtime::{Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig};
use wasmtime_wasi::WasiCtx;

use super::state::State;
use crate::bindings::Extension;

pub(crate) const TICK: Duration = Duration::from_millis(10);

/// A static: the one engine every component compiles on, immutable once built. Its epoch thread is detached and runs for the process's life.
pub(crate) static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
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

/// A static: built once from `ENGINE` and never changed after, so every extension links against the same host functions.
pub(crate) static LINKER: LazyLock<Linker<State>> = LazyLock::new(|| {
    let mut linker = Linker::new(&ENGINE);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI links");
    Extension::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("the host links");
    linker
});

/// Permission `network`: TCP and UDP sockets and name lookups, for protocols other than HTTP (LDAP...).
pub(crate) fn wasi_context(permissions: &[String]) -> WasiCtx {
    let mut builder = WasiCtx::builder();
    if permissions.iter().any(|p| p == "network") {
        builder.inherit_network().allow_ip_name_lookup(true);
    }
    builder.build()
}
