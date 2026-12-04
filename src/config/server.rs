use laravel::config::Section;

/// Identity shown to Jellyfin clients; keep Jellyfin's ServerId after an import so apps stay paired.
#[derive(Debug, Clone, Section)]
pub struct Server {
    #[env("SERVER_ID", default = "00000000000000000000000000000000")]
    pub id: String,
    #[env("SERVER_NAME", default = "Larafin")]
    pub name: String,
}

/// Like Jellyfin, a server without a `SERVER_ID` draws one on its first start and keeps it in storage: two new servers never share an id.
/// Runs in `main` before the runtime starts, so no other thread reads the environment yet.
pub fn draw_id() {
    let configured = std::env::var_os("SERVER_ID").is_some()
        || std::fs::read_to_string(".env").is_ok_and(|env| env.lines().any(|line| line.trim_start().starts_with("SERVER_ID=")));
    if configured {
        return;
    }
    let path = std::path::Path::new("storage/app/server_id");
    let id = match std::fs::read_to_string(path) {
        Ok(id) if id.trim().len() == 32 => id.trim().to_owned(),
        _ => {
            let id = laravel::str::uuid().simple().to_string();
            if let Err(error) = std::fs::create_dir_all("storage/app").and_then(|_| std::fs::write(path, &id)) {
                eprintln!("the server id could not be kept in {}: {error}", path.display());
            }
            id
        }
    };
    // SAFETY: single-threaded, see above.
    unsafe { std::env::set_var("SERVER_ID", id) };
}
