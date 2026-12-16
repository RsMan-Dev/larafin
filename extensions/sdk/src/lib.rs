//! The SDK of larafin's server extensions. Implement [`Extension`] (every hook has a default that does
//! nothing), list the hooks you implement in `extension.json`, then call [`export!`]:
//!
//! ```ignore
//! struct Hello;
//! impl larafin_sdk::Extension for Hello {
//!     fn handle(request: Request) -> Response { Response::text(200, "hello") }
//! }
//! larafin_sdk::export!(Hello);
//! ```

#[doc(hidden)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "../../wit",
        world: "extension",
        pub_export_macro: true,
        export_macro_name: "__export",
        default_bindings_module: "larafin_sdk::bindings",
    });
}

use std::marker::PhantomData;

use bindings::exports::larafin::extension::hooks::Guest;
pub use bindings::larafin::extension::host;
pub use bindings::larafin::extension::types::*;
pub use serde_json;

/// The hooks of `wit/extension.wit`; larafin calls only those `extension.json` lists.
pub trait Extension {
    fn handle(_request: Request) -> Response {
        Response::text(404, "not found")
    }
    fn on_event(_event: Event) {}
    fn run_task(name: String) -> Result<(), String> {
        Err(format!("no task `{name}`"))
    }
    fn detect_segments(_item: String) -> Result<Vec<Segment>, String> {
        Ok(Vec::new())
    }
    fn item_metadata(_item: String) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn item_images(_item: String) -> Result<Vec<RemoteImage>, String> {
        Ok(Vec::new())
    }
    fn find_lyrics(_item: String) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn search_subtitles(_item: String, _language: String) -> Result<Vec<SubtitleInfo>, String> {
        Ok(Vec::new())
    }
    fn fetch_subtitle(id: String) -> Result<SubtitleFile, String> {
        Err(format!("no subtitle `{id}`"))
    }
    fn check_password(_name: String, _password: String) -> Result<Option<bool>, String> {
        Ok(None)
    }
    fn playback_start(_item: String, _user: String, _device: Option<String>) -> PlaybackDecision {
        PlaybackDecision::Allow
    }
    fn intros(_item: String, _user: String) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn channel_entries(_folder: Option<String>) -> Result<Vec<ChannelEntry>, String> {
        Ok(Vec::new())
    }
    fn guide(_start: String, _end: String) -> Result<Vec<Programme>, String> {
        Ok(Vec::new())
    }
}

#[doc(hidden)]
pub struct Adapter<T>(PhantomData<T>);

impl<T: Extension> Guest for Adapter<T> {
    fn handle(request: Request) -> Response {
        T::handle(request)
    }
    fn on_event(event: Event) {
        T::on_event(event)
    }
    fn run_task(name: String) -> Result<(), String> {
        T::run_task(name)
    }
    fn detect_segments(item: String) -> Result<Vec<Segment>, String> {
        T::detect_segments(item)
    }
    fn item_metadata(item: String) -> Result<Option<String>, String> {
        T::item_metadata(item)
    }
    fn item_images(item: String) -> Result<Vec<RemoteImage>, String> {
        T::item_images(item)
    }
    fn find_lyrics(item: String) -> Result<Option<String>, String> {
        T::find_lyrics(item)
    }
    fn search_subtitles(item: String, language: String) -> Result<Vec<SubtitleInfo>, String> {
        T::search_subtitles(item, language)
    }
    fn fetch_subtitle(id: String) -> Result<SubtitleFile, String> {
        T::fetch_subtitle(id)
    }
    fn check_password(name: String, password: String) -> Result<Option<bool>, String> {
        T::check_password(name, password)
    }
    fn playback_start(item: String, user: String, device: Option<String>) -> PlaybackDecision {
        T::playback_start(item, user, device)
    }
    fn intros(item: String, user: String) -> Result<Vec<String>, String> {
        T::intros(item, user)
    }
    fn channel_entries(folder: Option<String>) -> Result<Vec<ChannelEntry>, String> {
        T::channel_entries(folder)
    }
    fn guide(start: String, end: String) -> Result<Vec<Programme>, String> {
        T::guide(start, end)
    }
}

/// Exports a type implementing [`Extension`] as the component's hooks.
#[macro_export]
macro_rules! export {
    ($extension:ty) => {
        type __LarafinExtension = $crate::Adapter<$extension>;
        $crate::bindings::__export!(__LarafinExtension with_types_in $crate::bindings);
    };
}

impl Response {
    pub fn new(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Response { status, headers: vec![("content-type".into(), content_type.into())], body }
    }

    pub fn text(status: u16, text: &str) -> Self {
        Self::new(status, "text/plain; charset=utf-8", text.as_bytes().to_vec())
    }

    /// A 200 body written in chunks by `write` while the route runs: the head goes out first, the chunks follow,
    /// and the response returned here is not sent.
    pub fn stream(content_type: &str, write: impl FnOnce(&mut Writer)) -> Self {
        Self::stream_with(&[("content-type", content_type)], write)
    }

    /// As [`Response::stream`], with the head's headers as given, such as a download's `content-disposition`.
    pub fn stream_with(headers: &[(&str, &str)], write: impl FnOnce(&mut Writer)) -> Self {
        let headers: Vec<(String, String)> = headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        if let Err(e) = host::stream_open(200, &headers) {
            return Self::text(500, &e);
        }
        write(&mut Writer);
        Response { status: 200, headers, body: Vec::new() }
    }

    pub fn json<T: serde::Serialize>(value: &T) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self::new(200, "application/json", body),
            Err(e) => Self::text(500, &e.to_string()),
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The body as JSON, or an error naming the status when the call failed.
    pub fn parse<T: serde::de::DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_slice(self.ok_body()?).map_err(|e| e.to_string())
    }

    /// The body as MessagePack (asked with [`Request::accept_msgpack`]), or an error naming the status when the call failed.
    pub fn msgpack<T: serde::de::DeserializeOwned>(&self) -> Result<T, String> {
        rmp_serde::from_slice(self.ok_body()?).map_err(|e| e.to_string())
    }

    fn ok_body(&self) -> Result<&[u8], String> {
        if !(200..300).contains(&self.status) {
            return Err(format!("HTTP {}: {}", self.status, String::from_utf8_lossy(&self.body[..self.body.len().min(300)])));
        }
        Ok(&self.body)
    }
}

impl Request {
    /// A request without body: `url` is a full URL for [`host::fetch`], a path for [`host::api`].
    pub fn get(url: &str) -> Self {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        Request { method: "GET".into(), path: path.into(), query: query.into(), headers: Vec::new(), body: Vec::new(), user: None }
    }

    pub fn post_json<T: serde::Serialize>(url: &str, value: &T) -> Self {
        let mut request = Self::get(url);
        request.method = "POST".into();
        request.headers.push(("content-type".into(), "application/json".into()));
        request.body = serde_json::to_vec(value).unwrap_or_default();
        request
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// The query string's value for `name`, percent-decoded.
    pub fn param(&self, name: &str) -> Option<String> {
        self.query.split('&').filter_map(|pair| pair.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| decode(v))
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_slice(&self.body).map_err(|e| e.to_string())
    }

    /// Asks larafin for MessagePack instead of JSON, for [`Response::msgpack`].
    pub fn accept_msgpack(self) -> Self {
        self.with_header("accept", "application/msgpack")
    }
}

/// Writes the chunks of a streamed body, see [`Response::stream`].
pub struct Writer;

impl Writer {
    /// Sends `chunk` now, waiting while the client is behind; an error once the client has gone.
    pub fn write(&mut self, chunk: &[u8]) -> Result<(), String> {
        host::body_write(chunk)
    }
}

/// The text of `key` in the request's language, with `{name}` replaced by the parameters; the key when none has it.
pub fn t(key: &str, params: &[(&str, &str)]) -> String {
    let params: Vec<(String, String)> = params.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
    host::translate(key, &params, None)
}

/// The extension's settings, as the admin saved them over the manifest's defaults.
pub fn settings<T: serde::de::DeserializeOwned>() -> Result<T, String> {
    serde_json::from_str(&host::settings()).map_err(|e| e.to_string())
}

/// The value kept in larafin's cache under `key` as JSON, else `fetch`'s, kept for `seconds`; an error is not kept.
pub fn cached_json<T: serde::Serialize + serde::de::DeserializeOwned>(
    key: &str,
    seconds: u32,
    fetch: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if let Some(value) = host::cache_get(key).and_then(|text| serde_json::from_str(&text).ok()) {
        return Ok(value);
    }
    let value = fetch()?;
    if let Ok(text) = serde_json::to_string(&value) {
        host::cache_put(key, &text, seconds);
    }
    Ok(value)
}

pub fn encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => {
                out.push('%');
                out.push(HEX[usize::from(b >> 4)] as char);
                out.push(HEX[usize::from(b & 15)] as char);
            }
        }
    }
    out
}

pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' => match bytes.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
                Some(b) => {
                    out.push(b);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn encoding_keeps_unreserved_and_escapes_the_rest() {
        assert_eq!(super::encode("AZaz09-_.~"), "AZaz09-_.~");
        assert_eq!(super::encode("a b/c?d&e=f%"), "a%20b%2Fc%3Fd%26e%3Df%25");
        assert_eq!(super::encode("é ü"), "%C3%A9%20%C3%BC");
        assert_eq!(super::encode(""), "");
    }

    #[test]
    fn decoding_reverses_encoding() {
        for text in ["a b", "é/ü?&=", "100%", "%zz", "%4"] {
            assert_eq!(super::decode(&super::encode(text)), text);
        }
        assert_eq!(super::decode("a+b%20c"), "a b c");
        assert_eq!(super::decode("%4"), "%4");
    }
}
