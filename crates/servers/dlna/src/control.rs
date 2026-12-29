//! The services a device drives: their descriptions, the SOAP actions asked of them, and the subscriptions a device makes to hear of changes.

use http::HeaderValue;
use laravel::prelude::*;

use larafin_xml::escape;

use crate::description::{CONNECTIONS, DIRECTORY, REGISTRAR};
use crate::request::{base, text_xml, viewer};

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
pub(crate) async fn service(Params(name): Params<String>, request: Request) -> laravel::Result<Response> {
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
pub(crate) struct Fault(pub(crate) u16, pub(crate) &'static str);

/// `POST /dlna/{service}/control`: an action asked in SOAP.
pub(crate) async fn control(Params(name): Params<String>, request: Request) -> laravel::Result<Response> {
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
        (_, "Browse" | "Search") => crate::directory::answer(&user, &base, &action, &argument).await?,
        (_, "GetSearchCapabilities") => one("SearchCaps", "dc:title,upnp:class"),
        (_, "GetSortCapabilities") => one("SortCaps", "dc:title,dc:date"),
        (_, "GetSystemUpdateID") => one("Id", &crate::directory::version().await?.to_string()),
        (_, "X_GetFeatureList") => one("FeatureList", SAMSUNG),
        (_, "GetProtocolInfo") => Ok(vec![("Source", crate::didl::protocols()), ("Sink", String::new())]),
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
pub(crate) async fn events(Params(name): Params<String>, request: Request) -> laravel::Result<Response> {
    viewer(&request).await?;
    actions(&name)?;
    let kept = request.headers().get("sid").cloned();
    let id = kept.or_else(|| HeaderValue::from_str(&format!("uuid:{}", laravel::str::uuid().hyphenated())).ok()).or_abort(400)?;
    let mut response = ().into_response();
    response.headers_mut().insert("sid", id);
    response.headers_mut().insert("timeout", HeaderValue::from_static("Second-1800"));
    Ok(response)
}
