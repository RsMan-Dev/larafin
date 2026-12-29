//! Backups as Jellyfin 10.11 makes them: an archive under `backups/` on the local disk, restored
//! once the server has stopped, before it starts again.

use laravel::validation::Valid;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use laravel::config::database::{Database, Source};
use laravel::db;
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::process::Process;
use laravel::storage;
use laravel::stream::TryStreamExt;
use serde::{Deserialize, Serialize};

use crate::models::{User, disk_file};
use crate::policies::AdminPolicy;

/// Folders of the local disk an archive may hold, and the option each one belongs to.
const FOLDERS: [(&str, &str); 6] = [("jellyfin/configuration", ""), ("fonts", ""), ("images", "Metadata"), ("trickplay", "Trickplay"), ("subtitles", "Subtitles"), ("attachments", "Subtitles")];

/// The layout of the archives this server writes and can restore.
const ENGINE_VERSION: &str = "1";

pub enum Target {
    Sqlite(PathBuf),
    Postgres(String),
}

/// The restore `POST /Backup/Restore` asked for; `main` runs it once the server has stopped.
static PENDING: Mutex<Option<(PathBuf, PathBuf, Target)>> = Mutex::new(None);

fn target() -> laravel::Result<Target> {
    let config = laravel::config();
    let database = config.section::<Database>();
    match &database.connections.get(&database.default).or_abort(500)?.source {
        Source::Url(url) if url.starts_with("postgres") => Ok(Target::Postgres(url.clone())),
        Source::Url(url) => Ok(Target::Sqlite(url.trim_start_matches("sqlite:").trim_start_matches("//").split('?').next().unwrap_or_default().into())),
        #[allow(unreachable_patterns)]
        Source::Sqlite(options) => Ok(Target::Sqlite(options.filename.clone())),
        #[allow(unreachable_patterns)]
        _ => Err(laravel::abort(500)),
    }
}

async fn archive(name: &str) -> laravel::Result<PathBuf> {
    let name = Path::new(name).file_name().and_then(|n| n.to_str()).filter(|n| n.ends_with(".tar.gz")).or_abort(404)?;
    let rel = format!("backups/{name}");
    storage::disk("local")?.exists(&rel).await?.then_some(()).or_abort(404)?;
    disk_file("local", &rel)
}

/// Whether every member of the archive reads back, which the manifest alone does not prove.
async fn readable(path: &Path) -> bool {
    Process::new(["tar".as_ref(), "-tzf".as_ref(), path.as_os_str()]).timeout(1.hours()).quietly().run().await.is_ok_and(|r| r.successful())
}

async fn manifest_of(path: &Path) -> Option<Manifest> {
    let out = Process::new(["tar".as_ref(), "-xzOf".as_ref(), path.as_os_str(), "manifest.json".as_ref()]).timeout(1.hours()).run().await.ok().filter(|r| r.successful())?;
    serde_json::from_slice(out.output_bytes()).ok()
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Options {
    #[serde(default)]
    metadata: bool,
    #[serde(default)]
    trickplay: bool,
    #[serde(default)]
    subtitles: bool,
    #[serde(default = "yes")]
    database: bool,
}

fn yes() -> bool {
    true
}

impl Options {
    /// Whether the archive takes the folders that `option` names; the empty name is the configuration.
    fn includes(&self, option: &str) -> bool {
        match option {
            "" => true,
            "Metadata" => self.metadata,
            "Trickplay" => self.trickplay,
            "Subtitles" => self.subtitles,
            _ => false,
        }
    }
}

// Missing fields read as empty: an archive of another layout is still listed, and refused on restore.
#[derive(Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct Manifest {
    server_version: String,
    backup_engine_version: String,
    date_created: String,
    path: String,
    options: Options,
}

/// `POST /Backup/Create`
pub async fn create(Authenticated(me): Authenticated<User>, Valid(options): Valid<Options>) -> laravel::Result<Json<Manifest>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let now = laravel::now();
    let name = format!("jellyfin-backup-{}.tar.gz", now.strftime("%Y%m%d%H%M%S"));
    let disk = storage::disk("local")?;
    let staging = format!(".backup-{}", laravel::str::uuid().simple());
    disk.make_directory(&staging).await?;
    disk.make_directory("backups").await?;
    let result = build(&staging, &name, options, &now.timestamp().to_string()).await;
    let _ = disk.delete_directory(&staging).await;
    Ok(Json(result?))
}

async fn build(staging: &str, name: &str, options: Options, date: &str) -> laravel::Result<Manifest> {
    let disk = storage::disk("local")?;
    // tar, pg_dump and VACUUM INTO take real paths, so they get the disk's root joined in.
    let root = disk_file("local", "")?;
    let staged = root.join(staging);
    let mut members = vec!["manifest.json".to_owned()];
    if options.database {
        match target()? {
            Target::Sqlite(_) => {
                let file = staged.join("database.sqlite").to_string_lossy().into_owned();
                db::query!("VACUUM INTO {file}").statement().await?;
                members.push("database.sqlite".into());
            }
            Target::Postgres(url) => {
                let file = staged.join("database.dump");
                Process::new(["pg_dump".as_ref(), "-Fc".as_ref(), "-f".as_ref(), file.as_os_str(), format!("--dbname={url}").as_ref()]).timeout(1.hours()).run().await?.ensure_successful()?;
                members.push("database.dump".into());
            }
        }
    }
    let mut folders = Vec::new();
    for (dir, option) in FOLDERS {
        if options.includes(option) && disk.directory_exists(dir).await? {
            folders.push(dir);
        }
    }
    let manifest = Manifest { server_version: crate::jellyfin::VERSION.to_owned(), backup_engine_version: ENGINE_VERSION.to_owned(), date_created: date.to_owned(), path: name.to_owned(), options };
    disk.put(&format!("{staging}/manifest.json"), serde_json::to_vec(&manifest)?).await?;
    let out = root.join("backups").join(name);
    let mut args: Vec<std::ffi::OsString> = vec!["tar".into(), "-czf".into(), out.into(), "-C".into(), staged.into()];
    args.extend(members.into_iter().map(Into::into));
    if !folders.is_empty() {
        args.extend(["-C".into(), root.into()]);
        args.extend(folders.into_iter().map(Into::into));
    }
    Process::new(args).timeout(1.hours()).run().await?.ensure_successful()?;
    Ok(manifest)
}

/// `GET /Backup`: the manifests of the archives, newest first.
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<Manifest>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let names: Vec<String> = storage::disk("local")?.files("backups").try_collect().await.unwrap_or_default();
    let mut list = Vec::new();
    for name in names {
        list.extend(manifest_of(&disk_file("local", &name)?).await);
    }
    list.sort_by(|a, b| b.date_created.cmp(&a.date_created));
    Ok(Json(list))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Archive {
    path: String,
}

/// `GET /Backup/Manifest?path=`
pub async fn manifest(Authenticated(me): Authenticated<User>, Query(q): Query<Archive>) -> laravel::Result<Json<Manifest>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(manifest_of(&archive(&q.path).await?).await.or_abort(404)?))
}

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
    super::maintenance::RESTART.store(true, std::sync::atomic::Ordering::SeqCst);
    super::maintenance::stop().map(|_| NoContent)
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
