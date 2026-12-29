//! The DLNA server as a television sees it: found by its description, browsed in SOAP, played from plain URLs.

use app::models::{Item, Library, User};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::testing::prelude::*;

fn dlna_app() -> Application {
    app::testing::configure().with_envs([("DLNA_USER", "Salon")]).create()
}

fn soap(action: &str, arguments: &[(&str, &str)]) -> String {
    let arguments: String = arguments.iter().map(|(name, value)| format!("<{name}>{value}</{name}>")).collect();
    format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action} xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\">{arguments}</u:{action}></s:Body></s:Envelope>")
}

/// The answer to a `Browse` of the children of `id`, its DIDL document unescaped.
async fn browse(app: &Application, id: &str, start: &str, count: &str) -> String {
    let body = soap("Browse", &[("ObjectID", id), ("BrowseFlag", "BrowseDirectChildren"), ("Filter", "*"), ("StartingIndex", start), ("RequestedCount", count), ("SortCriteria", "")]);
    let answer = app.post("/dlna/directory/control").header("content-type", "text/xml").body(body).await.assert_ok().text();
    larafin_xml::unescape(&answer)
}

async fn library() -> laravel::Result<Uuid> {
    create!(User { name: "Salon", password: "password" }).await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["films".into()]) }).await?;
    for (name, path) in [("Alpha & Co", "films/alpha.mkv"), ("Bravo", "films/bravo.mp4"), ("Charlie", "films/Charlie (2001)/VIDEO_TS/VIDEO_TS.IFO")] {
        create!(Item { library_id: films.id, kind: "Movie", name: name, sort_name: app::models::SortRules::default().key(name), path: path, runtime_seconds: 3723, size: 10 }).await?;
    }
    Ok(films.id)
}

#[laravel::test(app = dlna_app)]
async fn a_television_browses_and_plays(app: Application) -> laravel::Result<()> {
    let media = laravel::storage::fake("media")?;
    media.put("films/alpha.mkv", b"0123456789".to_vec()).await?;
    let films = app.scope(library).await?.simple().to_string();

    let description = app.get("/dlna/description.xml").header("host", "10.0.0.2:8096").await.assert_ok().text();
    assert!(description.contains("urn:schemas-upnp-org:device:MediaServer:1") && description.contains("http://10.0.0.2:8096/dlna/directory/control"), "{description}");
    let service = app.get("/dlna/directory/service.xml").await.assert_ok().text();
    assert!(service.contains("<name>Browse</name>") && service.contains("A_ARG_TYPE_ObjectID"), "{service}");

    assert!(browse(&app, "0", "0", "0").await.contains(&format!("<container id=\"{films}\" parentID=\"0\"")));
    assert!(browse(&app, &films, "0", "0").await.contains(&format!("id=\"{films}:latest\"")));
    let all = browse(&app, &format!("{films}:all"), "0", "2").await;
    assert!(all.contains("<NumberReturned>2</NumberReturned><TotalMatches>3</TotalMatches>") && all.contains("duration=\"1:02:03.000\"") && !all.contains("Charlie"), "{all}");
    // Escaped twice on the wire: once in the document, once in the answer that carries it.
    assert!(all.contains("<dc:title>Alpha &amp; Co</dc:title>") && all.contains("http-get:*:video/x-matroska:DLNA.ORG_OP=01"), "{all}");
    let rest = browse(&app, &format!("{films}:all"), "2", "2").await;
    assert!(rest.contains("Charlie") && rest.contains("/dlna/stream/") && !rest.contains("/dlna/file/"), "a disc is played by its stream alone: {rest}");

    let at = all.find("/dlna/file/").unwrap();
    let url = all[at..].split('<').next().unwrap();
    let part = app.get(url).header("range", "bytes=2-4").header("transferMode.dlna.org", "Streaming").await;
    part.assert_status(206).assert_header("content-type", "video/x-matroska").assert_header("transfermode.dlna.org", "Streaming");

    let fault = app.post("/dlna/directory/control").body(soap("Browse", &[("ObjectID", "nothing"), ("BrowseFlag", "BrowseDirectChildren")])).await.assert_status(500).text();
    assert!(fault.contains("<errorCode>701</errorCode>"), "{fault}");
    let found = app.post("/dlna/directory/control").body(soap("Search", &[("ContainerID", "0"), ("SearchCriteria", "upnp:class derivedfrom &quot;object.item.videoItem&quot; and dc:title contains &quot;brav&quot;")])).await.assert_ok().text();
    assert!(found.contains("Bravo") && !found.contains("Alpha"), "{found}");
    Ok(())
}

#[laravel::test(app = dlna_app)]
async fn only_the_local_network_is_answered(app: Application) -> laravel::Result<()> {
    app.scope(library).await?;
    app.get("/dlna/description.xml").await.assert_ok();
    app.get("/dlna/description.xml").header("x-forwarded-for", "10.0.0.9").await.assert_forbidden();
    app.post("/dlna/directory/control").header("x-forwarded-for", "203.0.113.7").body(soap("Browse", &[("ObjectID", "0")])).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn it_is_off_until_an_account_is_named(app: Application) -> laravel::Result<()> {
    app.get("/dlna/description.xml").await.assert_not_found();
    app.get(format!("/dlna/file/{}", Uuid::from_u128(1).simple())).await.assert_not_found();
    Ok(())
}
