use laravel::config::filesystems::{Filesystems, LocalDisk};
use laravel::config::{self, Env};

/// `media`: Jellyfin's `/media`; `jellyfin`: Jellyfin's config dir (metadata, data). Both read-only for us.
#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);
    if let Some(root) = env.get::<String>("LOCAL_DISK_ROOT") {
        filesystems.add_disk("local", LocalDisk::new(root).mount("/storage/private/local"));
    }
    filesystems.add_disk("extensions", LocalDisk::new(env.get::<String>("EXTENSIONS_ROOT").unwrap_or_else(|| "storage/extensions".into())));
    filesystems.add_disk("media", LocalDisk::new(env.get::<String>("MEDIA_ROOT").unwrap_or_else(|| "storage/dev/media".into())));
    filesystems.add_disk("jellyfin", LocalDisk::new(env.get::<String>("JELLYFIN_CONFIG_DIR").unwrap_or_else(|| "storage/dev/jfconfig".into())));
    filesystems
}
