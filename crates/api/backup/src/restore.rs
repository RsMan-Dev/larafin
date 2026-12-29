//! Restores: the request asks for one and the server restarts; the restore runs once the server has stopped, before it starts again.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_db::{AdminPolicy, User, disk_file};

use crate::archive::{ENGINE_VERSION, FOLDERS, archive, manifest_of, readable};
use crate::target::{Target, target};

/// The restore `POST /Backup/Restore` asked for; `main` runs it once the server has stopped.
// A static: it is written by a request and read by `main` after the application has stopped, when no container is left.
static PENDING: Mutex<Option<(PathBuf, PathBuf, Target)>> = Mutex::new(None);

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct RestoreRequest {
    #[serde(default)]
    archive_file_name: String,
}

/// `POST /Backup/Restore` with `{ArchiveFileName}`: the server restarts and restores on its way.
pub async fn restore(Authenticated(me): Authenticated<User>, Valid(body): Valid<RestoreRequest>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let path = archive(&body.archive_file_name).await?;
    let manifest = manifest_of(&path).await.or_abort(404)?;
    readable(&path).await.then_some(()).or_abort(404)?;
    (manifest.backup_engine_version == ENGINE_VERSION).then_some(()).or_abort(400)?;
    *PENDING.lock().unwrap() = Some((path, disk_file("local", "")?, target()?));
    larafin_maintenance::RESTART.store(true, std::sync::atomic::Ordering::SeqCst);
    larafin_maintenance::stop().map(|_| NoContent)
}

/// Run by `main` between the server's stop and its new start.
pub fn restore_pending() -> std::io::Result<()> {
    match PENDING.lock().unwrap().take() {
        Some((archive, root, target)) => restore_into(&archive, &root, &target),
        None => Ok(()),
    }
}

/// Unpacks next to the local disk, then puts each folder and the database in place.
// std::fs and Command stay: this runs after the server stopped, outside the runtime and the container.
pub fn restore_into(archive: &Path, root: &Path, target: &Target) -> std::io::Result<()> {
    let staging = root.join(format!(".restore-{}", std::process::id()));
    std::fs::create_dir_all(&staging)?;
    let done = (|| {
        run(Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(&staging))?;
        for (dir, _) in FOLDERS {
            if staging.join(dir).is_dir() {
                let _ = std::fs::remove_dir_all(root.join(dir));
                std::fs::create_dir_all(root.join(dir).parent().unwrap_or(root))?;
                std::fs::rename(staging.join(dir), root.join(dir))?;
            }
        }
        match target {
            Target::Sqlite(file) if staging.join("database.sqlite").is_file() => {
                for suffix in ["-wal", "-shm"] {
                    let _ = std::fs::remove_file(format!("{}{suffix}", file.display()));
                }
                std::fs::copy(staging.join("database.sqlite"), file).map(|_| ())
            }
            Target::Postgres(url) if staging.join("database.dump").is_file() => {
                run(Command::new("pg_restore").args(["--clean", "--if-exists", "--no-owner"]).arg(format!("--dbname={url}")).arg(staging.join("database.dump")))
            }
            _ => Ok(()),
        }
    })();
    let _ = std::fs::remove_dir_all(&staging);
    done
}

fn run(command: &mut Command) -> std::io::Result<()> {
    let status = command.status()?;
    status.success().then_some(()).ok_or_else(|| std::io::Error::other(format!("{command:?} failed: {status}")))
}
