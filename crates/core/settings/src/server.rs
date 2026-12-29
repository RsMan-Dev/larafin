use laravel::config::{Env, Section};
use std::sync::OnceLock;

/// Identity shown to Jellyfin clients; keep Jellyfin's ServerId after an import so apps stay paired.
/// `id` is only the configured value: read `server_id()`, which falls back to the kept id.
#[derive(Debug, Clone, Section)]
pub struct Server {
    #[env("SERVER_ID", default = "")]
    pub id: String,
    #[env("SERVER_NAME", default = "Larafin")]
    pub name: String,
}

/// The server's id: `SERVER_ID` when configured, else the id kept in storage. Like Jellyfin, a server without a `SERVER_ID` draws one on its first start and keeps it: two new servers never share an id.
pub fn server_id() -> &'static str {
    // Written once and never changed, and read by synchronous callers that need a `&'static str`: a `static`, not a service.
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| Env::from_process().get::<String>("SERVER_ID").unwrap_or_else(kept_or_drawn))
}

/// Where the id is kept, relative to the working directory the server starts in.
const KEPT_ID: &str = "storage/app/server_id";

fn kept_or_drawn() -> String {
    let path = std::path::Path::new(KEPT_ID);
    match std::fs::read_to_string(path) {
        Ok(id) if id.trim().len() == 32 => id.trim().to_owned(),
        _ => {
            let id = laravel::str::uuid().simple().to_string();
            if let Err(error) = std::fs::create_dir_all("storage/app").and_then(|_| std::fs::write(path, &id)) {
                eprintln!("the server id could not be kept in {}: {error}", path.display());
            }
            id
        }
    }
}

/// Jellyfin's ServerId: `data/device.txt` of its data folder, 32 hex digits behind a byte-order mark.
pub fn jellyfin_id(data_dir: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(data_dir.join("data/device.txt")).ok()?;
    let id = text.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace()).to_ascii_lowercase();
    (id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())).then_some(id)
}

/// Keeps `id` where `kept_or_drawn` reads it, for a server that has no `SERVER_ID`.
pub fn keep_id(id: &str) -> std::io::Result<()> {
    std::fs::create_dir_all("storage/app")?;
    std::fs::write(KEPT_ID, id)
}

#[cfg(test)]
mod tests {
    use super::Server;
    use crate::env_of;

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

    #[test]
    fn the_server_is_called_larafin_without_a_name() {
        let server = Server::from_env(&env_of(&[]));
        assert_eq!(server.name, "Larafin");
        assert!(server.id.is_empty());
    }

    #[test]
    fn the_server_takes_its_name_from_the_environment() {
        assert_eq!(Server::from_env(&env_of(&[("SERVER_NAME", "Salon")])).name, "Salon");
    }

    #[test]
    fn a_device_file_that_is_missing_gives_no_jellyfin_id() {
        let dir = std::env::temp_dir().join(format!("larafin-settings-missing-{}", std::process::id()));
        assert_eq!(super::jellyfin_id(&dir), None);
    }
}
