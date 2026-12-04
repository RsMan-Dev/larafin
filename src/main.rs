use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    app::config::server::draw_id();
    let code = app::configure().run();
    if app::jellyfin::api::maintenance::restarting() {
        use std::os::unix::process::CommandExt;
        if let Err(error) = app::jellyfin::api::backup::restore_pending() {
            tracing::error!("restore failed: {error}");
        }
        let exe = std::env::current_exe().unwrap_or_else(|_| std::env::args_os().next().unwrap_or_default().into());
        let error = std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec();
        tracing::error!("restart failed: {error}");
        return ExitCode::FAILURE;
    }
    code
}
