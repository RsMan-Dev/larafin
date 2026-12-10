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

/// Jellyfin's ServerId: `data/device.txt` of its data folder, 32 hex digits behind a byte-order mark.
pub fn jellyfin_id(data_dir: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(data_dir.join("data/device.txt")).ok()?;
    let id = text.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace()).to_ascii_lowercase();
    (id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())).then_some(id)
}

/// Keeps `id` where `draw_id` looks for it, for a server that has no `SERVER_ID`.
pub fn keep_id(id: &str) -> std::io::Result<()> {
    std::fs::create_dir_all("storage/app")?;
    std::fs::write("storage/app/server_id", id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_jellyfin_server_id() {
        let dir = std::env::temp_dir().join(format!("server-id-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/device.txt"), "\u{feff}FD7E7435FEA7427E80817D5E2809F123\n").unwrap();
        assert_eq!(super::jellyfin_id(&dir).as_deref(), Some("fd7e7435fea7427e80817d5e2809f123"));
        std::fs::write(dir.join("data/device.txt"), "short").unwrap();
        assert_eq!(super::jellyfin_id(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
