//! The DLNA media server, as Jellyfin's `dlna` plugin: televisions and players of the local network find the server (`ssdp`),
//! browse the libraries of one account (`directory`) and play from plain URLs. Off until `DLNA_USER` names the account.
//!
//! Nothing here asks for a password, as DLNA has none: every route answers the local network only, never a request a proxy passed on.

mod didl;
mod directory;
pub mod ssdp;

use http::{HeaderMap, HeaderValue};
use laravel::config::Section;
use laravel::http::middleware::Timeout;
use laravel::str::Uuid;

use crate::config::dlna::Dlna;
use crate::config::server::{Server, server_id};
use crate::config::transcoding::Transcoding;
use crate::hls;
use crate::jellyfin::{access, resources};
use crate::models::{Item, User};
use laravel::prelude::*;
use larafin_xml::escape;

const DEVICE: &str = "urn:schemas-upnp-org:device:MediaServer:1";
const DIRECTORY: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
const CONNECTIONS: &str = "urn:schemas-upnp-org:service:ConnectionManager:1";
/// Windows takes a server without it for no media source.
const REGISTRAR: &str = "urn:microsoft.com:service:X_MS_MediaReceiverRegistrar:1";

pub fn routes(route: &mut Router) {
    route.get("/dlna/description.xml", description);
    route.get("/dlna/{service}/service.xml", service);
    route.post("/dlna/{service}/control", control);
    route.post("/dlna/{service}/events", events);
    route.get("/dlna/file/{id}", file);
    route.get("/dlna/stream/{id}", stream);
    // A track inside a large film is read out of it first.
    route.get("/dlna/subtitles/{id}/{index}", subtitles).middleware(Timeout::after(10.minutes()));
}

/// The device's id: the server's own, so that a television knows it again.
fn udn() -> String {
    Uuid::parse_str(server_id()).map_or_else(|_| server_id().to_owned(), |id| id.hyphenated().to_string())
}

/// The account shown, for a request that comes straight from the local network.
async fn viewer(request: &Request) -> laravel::Result<User> {
    let name = laravel::config().section::<Dlna>().user.clone();
    if name.is_empty() {
        return Err(laravel::abort(404));
    }
    let proxied = ["x-forwarded-for", "forwarded", "x-real-ip"].iter().any(|h| request.headers().contains_key(*h));
    if proxied || !access::local(request.ip()).await? {
        return Err(laravel::abort(403));
    }
    let user = User::named(&name).await?.filter(|u| !u.is_disabled);
    user.ok_or_else(|| laravel::Error::msg(format!("DLNA_USER names no account in use: {name}")))
}

/// Where the device that asks reaches this server.
fn base(request: &Request) -> String {
    let host = request.headers().get("host").and_then(|h| h.to_str().ok()).unwrap_or_default();
    format!("http://{host}")
}

fn text_xml(body: String) -> Response {
    let mut response = (format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{body}")).into_response();
    response.headers_mut().insert("content-type", HeaderValue::from_static("text/xml; charset=\"utf-8\""));
    response.headers_mut().insert("ext", HeaderValue::from_static(""));
    response
}

/// `GET /dlna/description.xml`: what the server is, and where its services answer.
async fn description(request: Request) -> laravel::Result<Response> {
    viewer(&request).await?;
    let (base, name) = (escape(&base(&request)), escape(&laravel::config().section::<Server>().name));
    let service = |kind: &str, id: &str, path: &str| {
        format!("<service><serviceType>{kind}</serviceType><serviceId>{id}</serviceId><SCPDURL>{base}/dlna/{path}/service.xml</SCPDURL><controlURL>{base}/dlna/{path}/control</controlURL><eventSubURL>{base}/dlna/{path}/events</eventSubURL></service>")
    };
    let services = [
        service(DIRECTORY, "urn:upnp-org:serviceId:ContentDirectory", "directory"),
        service(CONNECTIONS, "urn:upnp-org:serviceId:ConnectionManager", "connections"),
        service(REGISTRAR, "urn:microsoft.com:serviceId:X_MS_MediaReceiverRegistrar", "registrar"),
    ];
    Ok(text_xml(format!(
        "<root xmlns=\"urn:schemas-upnp-org:device-1-0\" xmlns:dlna=\"urn:schemas-dlna-org:device-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><device>\
        <dlna:X_DLNADOC>DMS-1.50</dlna:X_DLNADOC><deviceType>{DEVICE}</deviceType><friendlyName>{name}</friendlyName><manufacturer>Larafin</manufacturer>\
        <modelDescription>UPnP/AV 1.0 Compliant Media Server</modelDescription><modelName>Larafin</modelName><modelNumber>{}</modelNumber><serialNumber>{}</serialNumber>\
        <UDN>uuid:{}</UDN><presentationURL>{base}/</presentationURL><serviceList>{}</serviceList></device></root>",
        env!("CARGO_PKG_VERSION"), server_id(), udn(), services.concat()
    )))
}

/// The actions of each service: their arguments in, then out.
type Action = (&'static str, &'static [&'static str], &'static [&'static str]);

const DIRECTORY_ACTIONS: &[Action] = &[
    ("Browse", &["ObjectID", "BrowseFlag", "Filter", "StartingIndex", "RequestedCount", "SortCriteria"], &["Result", "NumberReturned", "TotalMatches", "UpdateID"]),
    ("Search", &["ContainerID", "SearchCriteria", "Filter", "StartingIndex", "RequestedCount", "SortCriteria"], &["Result", "NumberReturned", "TotalMatches", "UpdateID"]),
    ("GetSearchCapabilities", &[], &["SearchCaps"]),
    ("GetSortCapabilities", &[], &["SortCaps"]),
    ("GetSystemUpdateID", &[], &["Id"]),
    ("X_GetFeatureList", &[], &["FeatureList"]),
];
const CONNECTION_ACTIONS: &[Action] = &[
    ("GetProtocolInfo", &[], &["Source", "Sink"]),
    ("GetCurrentConnectionIDs", &[], &["ConnectionIDs"]),
    ("GetCurrentConnectionInfo", &["ConnectionID"], &["RcsID", "AVTransportID", "ProtocolInfo", "PeerConnectionManager", "PeerConnectionID", "Direction", "Status"]),
];
const REGISTRAR_ACTIONS: &[Action] = &[("IsAuthorized", &["DeviceID"], &["Result"]), ("IsValidated", &["DeviceID"], &["Result"]), ("RegisterDevice", &["RegistrationReqMsg"], &["RegistrationRespMsg"])];

fn actions(service: &str) -> laravel::Result<(&'static str, &'static [Action])> {
    match service {
        "directory" => Ok((DIRECTORY, DIRECTORY_ACTIONS)),
        "connections" => Ok((CONNECTIONS, CONNECTION_ACTIONS)),
        "registrar" => Ok((REGISTRAR, REGISTRAR_ACTIONS)),
        _ => Err(laravel::abort(404)),
    }
}

/// `GET /dlna/{service}/service.xml`: the actions of a service, each argument with a state variable of its own.
async fn service(Params(name): Params<String>, request: Request) -> laravel::Result<Response> {
    viewer(&request).await?;
    let (_, actions) = actions(&name)?;
    let kind = |argument: &str| match argument {
        "StartingIndex" | "RequestedCount" | "NumberReturned" | "TotalMatches" | "UpdateID" | "Id" => "ui4",
        "ConnectionID" | "RcsID" | "AVTransportID" | "PeerConnectionID" => "i4",
        "Result" if name == "registrar" => "int",
        "RegistrationReqMsg" | "RegistrationRespMsg" => "bin.base64",
        _ => "string",
    };
    let argument = |name: &str, way: &str| format!("<argument><name>{name}</name><direction>{way}</direction><relatedStateVariable>A_ARG_TYPE_{name}</relatedStateVariable></argument>");
    let list = actions.iter().map(|(action, takes, gives)| {
        let arguments: String = takes.iter().map(|a| argument(a, "in")).chain(gives.iter().map(|a| argument(a, "out"))).collect();
        format!("<action><name>{action}</name><argumentList>{arguments}</argumentList></action>")
    });
    let variables: std::collections::BTreeSet<&str> = actions.iter().flat_map(|(_, takes, gives)| takes.iter().chain(*gives)).copied().collect();
    let variables: String = variables.iter().map(|v| format!("<stateVariable sendEvents=\"no\"><name>A_ARG_TYPE_{v}</name><dataType>{}</dataType></stateVariable>", kind(v))).collect();
    Ok(text_xml(format!(
        "<scpd xmlns=\"urn:schemas-upnp-org:service-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><actionList>{}</actionList><serviceStateTable>{variables}</serviceStateTable></scpd>",
        list.collect::<String>()
    )))
}

/// A refusal in UPnP's own terms: its code and its words.
struct Fault(u16, &'static str);

/// `POST /dlna/{service}/control`: an action asked in SOAP.
async fn control(Params(name): Params<String>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let (kind, known) = actions(&name)?;
    let base = base(&request);
    let body = request.content().or_abort(400)?.to_vec();
    let body = String::from_utf8_lossy(&body);
    let tree = larafin_xml::tree(&body).or_abort(400)?;
    // The action is the only child of the SOAP body, under whatever prefix the device chose.
    let local = |name: &str| name.rsplit(':').next().unwrap_or_default().to_owned();
    let asked = tree.kids.iter().find(|kid| local(&kid.name) == "Body").and_then(|body| body.kids.first()).or_abort(400)?;
    let action = local(&asked.name);
    let argument = |name: &str| asked.kids.iter().find(|kid| local(&kid.name) == name).map(|kid| kid.text.trim().to_owned()).unwrap_or_default();
    let one = |name: &'static str, value: &str| Ok(vec![(name, value.to_owned())]);
    let answer = match (known.iter().any(|(known, ..)| *known == action), action.as_str()) {
        (false, _) => Err(Fault(401, "Invalid Action")),
        (_, "Browse" | "Search") => directory::answer(&user, &base, &action, &argument).await?,
        (_, "GetSearchCapabilities") => one("SearchCaps", "dc:title,upnp:class"),
        (_, "GetSortCapabilities") => one("SortCaps", "dc:title,dc:date"),
        (_, "GetSystemUpdateID") => one("Id", &directory::version().await?.to_string()),
        (_, "X_GetFeatureList") => one("FeatureList", SAMSUNG),
        (_, "GetProtocolInfo") => Ok(vec![("Source", didl::protocols()), ("Sink", String::new())]),
        (_, "GetCurrentConnectionIDs") => one("ConnectionIDs", "0"),
        (_, "GetCurrentConnectionInfo") => {
            let fixed = [("RcsID", "-1"), ("AVTransportID", "-1"), ("ProtocolInfo", ""), ("PeerConnectionManager", ""), ("PeerConnectionID", "-1"), ("Direction", "Output"), ("Status", "OK")];
            Ok(fixed.map(|(name, value)| (name, value.to_owned())).to_vec())
        }
        (_, "IsAuthorized" | "IsValidated") => one("Result", "1"),
        _ => one("RegistrationRespMsg", ""),
    };
    let envelope = |body: String| format!("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>{body}</s:Body></s:Envelope>");
    Ok(match answer {
        Ok(values) => {
            let values: String = values.iter().map(|(name, value)| format!("<{name}>{}</{name}>", escape(value))).collect();
            text_xml(envelope(format!("<u:{action}Response xmlns:u=\"{kind}\">{values}</u:{action}Response>")))
        }
        Err(Fault(code, words)) => {
            let fault = format!("<s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{code}</errorCode><errorDescription>{words}</errorDescription></UPnPError></detail></s:Fault>");
            let mut response = text_xml(envelope(fault));
            *response.status_mut() = http::StatusCode::INTERNAL_SERVER_ERROR;
            response
        }
    })
}

/// Samsung's televisions ask where each kind of media starts: at the root for all.
const SAMSUNG: &str = "<Features xmlns=\"urn:schemas-upnp-org:av:avs\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"urn:schemas-upnp-org:av:avs http://www.upnp.org/schemas/av/avs.xsd\"><Feature name=\"samsung.com_BASICVIEW\" version=\"1\"><container id=\"0\" type=\"object.item.imageItem\"/><container id=\"0\" type=\"object.item.audioItem\"/><container id=\"0\" type=\"object.item.videoItem\"/></Feature></Features>";

/// `SUBSCRIBE` and `UNSUBSCRIBE /dlna/{service}/events` (sent here as a POST by `larafin_casing::rewrite`): taken, so that a device goes
/// on, but no event follows, as no variable of the services has any to send.
async fn events(Params(name): Params<String>, request: Request) -> laravel::Result<Response> {
    viewer(&request).await?;
    actions(&name)?;
    let kept = request.headers().get("sid").cloned();
    let id = kept.or_else(|| HeaderValue::from_str(&format!("uuid:{}", laravel::str::uuid().hyphenated())).ok()).or_abort(400)?;
    let mut response = ().into_response();
    response.headers_mut().insert("sid", id);
    response.headers_mut().insert("timeout", HeaderValue::from_static("Second-1800"));
    Ok(response)
}

/// What a device asks to hear about a stream before it plays it.
fn told(mut response: Response, asked: &HeaderMap, features: &str) -> Response {
    let mode = asked.get("transfermode.dlna.org").cloned().unwrap_or(HeaderValue::from_static("Streaming"));
    response.headers_mut().insert("transfermode.dlna.org", mode);
    if let Ok(features) = HeaderValue::from_str(features) {
        response.headers_mut().insert("contentfeatures.dlna.org", features);
    }
    response
}

fn id_of(id: &str) -> laravel::Result<Uuid> {
    resources::parse_id(id.split('.').next().unwrap_or_default()).or_abort(404)
}

/// `GET /dlna/file/{id}`: the file as it is, from any byte.
async fn file(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let item = access::playable(&user, id_of(&id)?).await?;
    if item.disc().is_some() {
        return Err(laravel::abort(404));
    }
    let mut response = item.stream()?;
    response.headers_mut().insert("content-type", HeaderValue::from_static(didl::mime(&item)));
    if let (Some(subtitle), true) = (didl::subtitle(&item), request.headers().contains_key("getcaptioninfo.sec"))
        && let Ok(url) = HeaderValue::from_str(&didl::subtitle_url(&base(&request), &item, subtitle)) {
            response.headers_mut().insert("captioninfo.sec", url);
        }
    Ok(told(response, request.headers(), didl::DIRECT))
}

/// `GET /dlna/stream/{id}`: the film made again as every device plays it, H.264 and AAC in MPEG-TS, from any time.
async fn stream(Params(id): Params<String>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let item = access::playable(&user, id_of(&id)?).await?;
    let from = request.headers().get("timeseekrange.dlna.org").and_then(|h| h.to_str().ok()).and_then(seek);
    let length = didl::seconds(&item).unwrap_or_default();
    if from.is_some_and(|from| from >= length) {
        return Err(laravel::abort(416));
    }
    let mut response = if request.method() == http::Method::HEAD {
        ().into_response()
    } else {
        let output = hls::Output { video_codec: Some("h264".to_owned()), audio_codec: Some("aac".to_owned()), max_audio_channels: Some(2), start_time_ticks: from.map(|from| (from * 1e7) as i64), ..Default::default() };
        hls::progressive(&transcoding, &item, &output, "ts").await?.into_response()
    };
    response.headers_mut().insert("content-type", HeaderValue::from_static(didl::STREAM_MIME));
    if let Some(from) = from
        && let Ok(range) = HeaderValue::from_str(&format!("npt={from:.3}-{length:.3}/{length:.3}")) {
            response.headers_mut().insert("timeseekrange.dlna.org", range);
        }
    Ok(told(response, request.headers(), didl::MADE))
}

/// The start of `npt=123.4-` or `npt=0:02:03.4-`, in seconds.
fn seek(range: &str) -> Option<f64> {
    let start = range.trim().strip_prefix("npt=")?.split('-').next()?;
    start.split(':').try_fold(0.0, |all, part| Some(all * 60.0 + part.trim().parse::<f64>().ok().filter(|n| *n >= 0.0)?))
}

/// `GET /dlna/subtitles/{id}/{index}.srt`: a text subtitle.
async fn subtitles(Params((id, index)): Params<(String, String)>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let item: Item = access::playable(&user, id_of(&id)?).await?;
    let index: i64 = index.split('.').next().and_then(|n| n.parse().ok()).or_abort(404)?;
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    let stream = streams.iter().find(|s| s.kind == "Subtitle" && s.index == Some(index) && hls::text(s)).or_abort(404)?;
    let (path, index) = match stream.path.as_deref().filter(|_| stream.is_external) {
        Some(external) => (crate::models::disk_file(if stream.uploaded { "local" } else { "media" }, external)?, None),
        None => (item.local_path()?, Some(crate::models::file_index(streams, index) as u32)),
    };
    let made = hls::subtitles(&transcoding.ffmpeg, &path, item.id, index, &index.into_iter().collect::<Vec<_>>(), "srt").await?;
    let mut response = made.into_response();
    response.headers_mut().insert("content-type", HeaderValue::from_static("text/srt; charset=utf-8"));
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::seek;

    #[test]
    fn a_time_asked_is_read_in_seconds() {
        assert_eq!(seek("npt=123.5-"), Some(123.5));
        assert_eq!(seek("npt=1:02:03.5-1:10:00"), Some(3723.5));
        assert_eq!((seek("bytes=0-"), seek("npt=now-"), seek("npt=-5-")), (None, None, None));
    }
}
