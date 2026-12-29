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

#[cfg(test)]
mod tests {
    use super::filesystems;
    use crate::env_of;
    use laravel::config::filesystems::DiskConfig;
    use std::path::Path;

    #[test]
    fn the_extension_media_and_jellyfin_disks_are_always_there() {
        let disks = filesystems(&env_of(&[])).disks;
        assert!(["extensions", "media", "jellyfin"].iter().all(|name| disks.contains_key(*name)));
    }

    #[test]
    fn the_media_disk_is_storage_dev_media_by_default() {
        let disks = filesystems(&env_of(&[])).disks;
        assert!(matches!(&disks["media"], DiskConfig::Local(local) if local.root == Path::new("storage/dev/media")));
    }

    #[test]
    fn the_local_disk_is_rooted_where_its_root_is_set() {
        let disks = filesystems(&env_of(&[("LOCAL_DISK_ROOT", "local-root-under-test")])).disks;
        assert!(matches!(&disks["local"], DiskConfig::Local(local) if local.root == Path::new("local-root-under-test")));
    }
}
