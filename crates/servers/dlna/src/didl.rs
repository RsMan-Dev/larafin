//! The items as DLNA describes them (DIDL-Lite): what a device shows, and the addresses and forms it may play each in.

use larafin_db::{Item, MediaStream};
use larafin_xml::escape;

/// The file: from any byte (`OP=01`), as stored (`CI=0`), streamed in the background or not, from DLNA 1.5 on (`FLAGS`).
pub(crate) const DIRECT: &str = "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";

/// The stream made on demand: from any time (`OP=10`), converted (`CI=1`).
pub(crate) const MADE: &str = "DLNA.ORG_OP=10;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000";

pub(crate) const STREAM_MIME: &str = "video/mpeg";

/// The types this server gives, as `GetProtocolInfo` lists them.
const TYPES: [&str; 17] = [
    "video/mpeg", "video/mp4", "video/x-matroska", "video/webm", "video/avi", "video/quicktime", "video/x-ms-wmv", "video/mp2t", "audio/mpeg", "audio/mp4", "audio/flac", "audio/ogg", "audio/wav", "audio/x-ms-wma",
    "image/jpeg", "image/png", "image/gif",
];

pub(crate) fn protocols() -> String {
    TYPES.map(|kind| format!("http-get:*:{kind}:*")).join(",")
}

/// The type of the item's file, by its extension: a device chooses its reader by it.
pub(crate) fn mime(item: &Item) -> &'static str {
    let extension = item.path.as_deref().and_then(|p| p.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "mkv" => "video/x-matroska",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "avi" => "video/avi",
        "mov" => "video/quicktime",
        "wmv" | "asf" => "video/x-ms-wmv",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        "mpg" | "mpeg" | "vob" | "m2v" => "video/mpeg",
        "mp3" => "audio/mpeg",
        "m4a" | "m4b" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "wma" => "audio/x-ms-wma",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        _ => "application/octet-stream",
    }
}

pub(crate) fn seconds(item: &Item) -> Option<f64> {
    let ticks = item.media_data().and_then(|m| m.duration_ticks).filter(|t| *t > 0).map(|t| t as f64 / 1e7);
    ticks.or_else(|| item.runtime_seconds.map(f64::from))
}

/// The text subtitle offered beside the film: the default one, else the first.
pub(crate) fn subtitle(item: &Item) -> Option<i64> {
    let texts: Vec<&MediaStream> = item.media_data()?.streams.iter().filter(|s| s.kind == "Subtitle" && larafin_hls::text(s)).collect();
    texts.iter().find(|s| s.is_default).or(texts.first())?.index
}

pub(crate) fn subtitle_url(base: &str, item: &Item, index: i64) -> String {
    format!("{base}/dlna/subtitles/{}/{index}.srt", item.id.simple())
}

fn clock(seconds: f64) -> String {
    let whole = seconds as i64;
    format!("{}:{:02}:{:02}.{:03}", whole / 3600, whole / 60 % 60, whole % 60, (seconds.fract() * 1000.0) as i64)
}

pub(crate) fn document(objects: &str) -> String {
    format!("<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" xmlns:dlna=\"urn:schemas-dlna-org:metadata-1-0/\" xmlns:sec=\"http://www.sec.co.kr/\">{objects}</DIDL-Lite>")
}

/// A folder of the server's own.
pub(crate) fn folder(id: &str, parent: &str, title: &str) -> String {
    container(id, parent, title, "object.container.storageFolder", "")
}

fn container(id: &str, parent: &str, title: &str, class: &str, more: &str) -> String {
    format!("<container id=\"{}\" parentID=\"{}\" restricted=\"1\" searchable=\"1\"><dc:title>{}</dc:title><upnp:class>{class}</upnp:class>{more}</container>", escape(id), escape(parent), escape(title))
}

/// `item` in the folder `parent`: a container when it holds others, else what to play. `apart`: out of its series, whose name it
/// then says.
pub(crate) fn item(item: &Item, parent: &str, base: &str, apart: bool) -> String {
    let id = item.id.simple().to_string();
    let base = &escape(base);
    let art = item.images.as_ref().map(|_| format!("<upnp:albumArtURI dlna:profileID=\"JPEG_MED\">{base}/Items/{id}/Images/Primary?maxWidth=480&amp;maxHeight=480&amp;format=Jpg</upnp:albumArtURI>")).unwrap_or_default();
    let class = match item.kind.as_str() {
        "MusicArtist" => "object.container.person.musicArtist",
        "MusicAlbum" => "object.container.album.musicAlbum",
        "Playlist" => "object.container.playlistContainer",
        "PhotoAlbum" => "object.container.album.photoAlbum",
        "Series" | "Season" | "BoxSet" | "Folder" => "object.container.storageFolder",
        "Movie" => "object.item.videoItem.movie",
        "MusicVideo" => "object.item.videoItem.musicVideoClip",
        "Audio" => "object.item.audioItem.musicTrack",
        "AudioBook" => "object.item.audioItem.audioBook",
        "Photo" => "object.item.imageItem.photo",
        _ => "object.item.videoItem",
    };
    let title = title(item, apart);
    if class.starts_with("object.container") {
        return container(&id, parent, &title, class, &art);
    }
    let mut out = format!("<item id=\"{id}\" parentID=\"{}\" restricted=\"1\"><dc:title>{}</dc:title><upnp:class>{class}</upnp:class>", escape(parent), escape(&title));
    if let Some(date) = item.premiere_date {
        out += &format!("<dc:date>{date}</dc:date>");
    }
    if let Some(overview) = item.overview.as_deref().filter(|o| !o.is_empty()) {
        // Shown on a television: a long one is more than some take.
        let short: String = overview.chars().take(500).collect();
        out += &format!("<dc:description>{}</dc:description>", escape(&short));
    }
    if item.kind == "Audio" {
        for artist in item.artists.as_ref().map(|a| a.iter().cloned().collect::<Vec<_>>()).unwrap_or_default() {
            out += &format!("<upnp:artist>{}</upnp:artist>", escape(&artist));
        }
        if let Some(album) = &item.album {
            out += &format!("<upnp:album>{}</upnp:album>", escape(album));
        }
        if let Some(number) = item.index_number {
            out += &format!("<upnp:originalTrackNumber>{number}</upnp:originalTrackNumber>");
        }
    }
    out += &art;
    out += &played(item, &id, base, class.starts_with("object.item.videoItem"));
    out + "</item>"
}

fn title(item: &Item, apart: bool) -> String {
    if item.kind != "Episode" {
        return item.name.clone();
    }
    let number = match (item.parent_index_number, item.index_number) {
        (Some(season), Some(episode)) if apart => format!("S{season:02}E{episode:02} - "),
        (_, Some(episode)) => format!("{episode:02} - "),
        _ => String::new(),
    };
    let series = (*item.series).as_ref().filter(|_| apart).map(|series| format!("{} - ", series.name)).unwrap_or_default();
    format!("{series}{number}{}", item.name)
}

/// The forms the item is offered in: its file, then for a film the stream every device plays.
fn played(item: &Item, id: &str, base: &str, video: bool) -> String {
    let media = item.media_data();
    let stream = |kind: &str| media.and_then(|m| m.streams.iter().find(|s| s.kind == kind));
    let mut about = String::new();
    if let Some(length) = seconds(item) {
        about += &format!(" duration=\"{}\"", clock(length));
    }
    let size = stream("Video").and_then(|v| v.width.zip(v.height)).map(|(w, h)| format!(" resolution=\"{w}x{h}\"")).unwrap_or_default();
    let mut own = about.clone() + &size;
    if let Some(bytes) = item.size {
        own += &format!(" size=\"{bytes}\"");
    }
    // DLNA's rate is in bytes.
    if let Some(rate) = media.and_then(|m| m.bitrate) {
        own += &format!(" bitrate=\"{}\"", rate / 8);
    }
    if let Some(audio) = stream("Audio") {
        own += &audio.channels.map(|n| format!(" nrAudioChannels=\"{n}\"")).unwrap_or_default();
        own += &audio.sample_rate.map(|n| format!(" sampleFrequency=\"{n}\"")).unwrap_or_default();
    }
    let mut out = String::new();
    // A disc is several files: only the stream plays it.
    if item.disc().is_none() {
        let extension = item.path.as_deref().and_then(|p| p.rsplit_once('.')).map(|(_, e)| e).filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or("bin");
        out += &format!("<res protocolInfo=\"http-get:*:{}:{DIRECT}\"{own}>{base}/dlna/file/{id}.{extension}</res>", mime(item));
    }
    if video {
        out += &format!("<res protocolInfo=\"http-get:*:{STREAM_MIME}:{MADE}\"{about}>{base}/dlna/stream/{id}.ts</res>");
        if let Some(index) = subtitle(item) {
            let url = subtitle_url(base, item, index);
            out += &format!("<res protocolInfo=\"http-get:*:text/srt:*\">{url}</res><sec:CaptionInfoEx sec:type=\"srt\">{url}</sec:CaptionInfoEx>");
        }
    }
    out
}
