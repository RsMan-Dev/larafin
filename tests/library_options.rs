use larafin_db::{Item, Library};
use larafin_scan::scan;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("library-options-{}", std::process::id()))
}

/// Two folders each holding a film, and a fake ffprobe whose format tags carry a title.
fn films_app() -> Application {
    let root = root();
    let _ = std::fs::remove_dir_all(&root);
    for file in ["titled/Film (2001)/Film (2001).mkv", "plain/Autre (2002)/Autre (2002).mkv"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "").unwrap();
    }
    let probe = root.join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\",\"tags\":{\"title\":\"Titre embarqué\"}}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", probe.to_str().unwrap())]).create()
}

async fn names(library: &Library) -> laravel::Result<Vec<String>> {
    Ok(Item::query().filter(Item::library_id.eq(library.id)).get().await?.into_iter().map(|i| i.name).collect())
}

#[laravel::test(app = films_app)]
async fn embedded_titles_name_a_film_only_when_its_library_reads_them(_app: Application) -> laravel::Result<()> {
    let probe = root().join("ffprobe.sh");
    let probe = probe.to_str().unwrap();
    let titled = create!(Library { name: "Titres", kind: "movies", paths: laravel::db::Json(vec!["titled".into()]), options: Some(json!({ "EnableEmbeddedTitles": true })) }).await?;
    let plain = create!(Library { name: "Dossiers", kind: "movies", paths: laravel::db::Json(vec!["plain".into()]), options: Some(json!({ "EnableEmbeddedTitles": false })) }).await?;

    assert_eq!(scan(&titled, probe).await?.added, 1);
    assert_eq!(scan(&plain, probe).await?.added, 1);
    assert_eq!(names(&titled).await?, ["Titre embarqué"]);
    assert_eq!(names(&plain).await?, ["Autre (2002)"]);
    Ok(())
}
