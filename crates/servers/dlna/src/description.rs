//! `GET /dlna/description.xml`: what the server is, and the address of each of its services.

use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_settings::{Server, server_id};
use larafin_xml::escape;

use crate::request::{base, text_xml, viewer};

pub(crate) const DEVICE: &str = "urn:schemas-upnp-org:device:MediaServer:1";

pub(crate) const DIRECTORY: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";

pub(crate) const CONNECTIONS: &str = "urn:schemas-upnp-org:service:ConnectionManager:1";

/// Windows takes a server without it for no media source.
pub(crate) const REGISTRAR: &str = "urn:microsoft.com:service:X_MS_MediaReceiverRegistrar:1";

/// The device's id: the server's own, so that a television knows it again.
pub(crate) fn udn() -> String {
    Uuid::parse_str(server_id()).map_or_else(|_| server_id().to_owned(), |id| id.hyphenated().to_string())
}

/// `GET /dlna/description.xml`: what the server is, and where its services answer.
pub(crate) async fn description(request: Request) -> laravel::Result<Response> {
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
