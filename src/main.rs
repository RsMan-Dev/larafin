use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    app::config::server::draw_id();
    let code = app::configure().run();
    if app::jellyfin::api::maintenance::restarting() {
        if let Err(error) = app::jellyfin::api::backup::restore_pending() {
            tracing::error!("restore failed: {error}");
        }
        let exe = std::env::current_exe().unwrap_or_else(|_| std::env::args_os().next().unwrap_or_default().into());
        let mut command = std::process::Command::new(exe);
        command.args(std::env::args_os().skip(1));
        #[cfg(unix)]
        let error = std::os::unix::process::CommandExt::exec(&mut command);
        // No exec on Windows: run the new server as a child and exit with its status.
        #[cfg(not(unix))]
        let error = match command.status() {
            Ok(status) => return ExitCode::from(status.code().unwrap_or(1) as u8),
            Err(error) => error,
        };
        tracing::error!("restart failed: {error}");
        return ExitCode::FAILURE;
    }
    code
}
