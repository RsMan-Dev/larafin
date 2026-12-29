//! The pictures a provider or an extension names: fetched from a trusted host, stored, and put on the item.

use std::net::IpAddr;

use laravel::http::client;

use larafin_db::{Image, Item};

use crate::tmdb::IMAGES;

/// The image hosts a remote picture may come from; the URL comes from the client.
const HOSTS: [&str; 4] = [IMAGES, "https://www.theaudiodb.com/", "https://r2.theaudiodb.com/", "https://m.media-amazon.com/"];

pub async fn download_into(item: &mut Item, kind: &str, url: &str) -> laravel::Result<()> {
    let entry = fetch_image(url, kind, &item.id.simple().to_string()).await?;
    store_picture(item, entry).await
}

/// Saves a provider's picture in place of the one of its kind; a frame of the video it replaces is deleted with its file.
async fn store_picture(item: &mut Item, entry: Image) -> laravel::Result<()> {
    let frames: Vec<Image> = item.images.as_deref().into_iter().flatten().filter(|i| i.kind == entry.kind && item.is_frame(i)).cloned().collect();
    crate::edit::add_image(item, entry).await?;
    for frame in &frames {
        larafin_images::forget(frame).await?;
    }
    Ok(())
}

/// An extension's picture: any https URL to a public host, with the same limits as the providers' pictures.
pub async fn download_from_extension(item: &mut Item, kind: &str, url: &str) -> laravel::Result<()> {
    if !public_https(url) {
        return Err(laravel::abort(400));
    }
    let entry = fetch_bytes(url, kind, &item.id.simple().to_string()).await?;
    store_picture(item, entry).await
}

/// https to a public name or address: no `localhost`, `.local`, single-label or private, loopback, link-local IPv4 address.
fn public_https(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains(['@', '[']) || url.contains("..") {
        return false;
    }
    let host = authority.rsplit_once(':').map_or(authority, |(host, _)| host);
    if !host.contains('.') || host.ends_with(".localhost") || host.ends_with(".local") {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast()),
        Ok(IpAddr::V6(_)) => false,
        Err(_) => true,
    }
}

/// Stores a remote picture under `name`; only the providers' image hosts are trusted, the URL comes from the client.
pub(crate) async fn fetch_image(url: &str, kind: &str, name: &str) -> laravel::Result<Image> {
    if !HOSTS.iter().any(|host| url.starts_with(host)) || url.contains("..") {
        return Err(laravel::abort(400));
    }
    fetch_bytes(url, kind, name).await
}

async fn fetch_bytes(url: &str, kind: &str, name: &str) -> laravel::Result<Image> {
    let response = client::get(url).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    larafin_images::store_bytes(response.bytes().to_vec(), kind, name).await
}

#[cfg(test)]
mod tests {
    use super::public_https;

    #[test]
    fn extension_pictures_come_from_public_https_hosts_only() {
        assert!(public_https("https://s4.anilist.co/file/a.jpg"));
        assert!(public_https("https://assets.fanart.tv/fanart/x.jpg?v=1"));
        assert!(public_https("https://example.com:8443/a.jpg"));
        for url in ["http://s4.anilist.co/a.jpg", "https://localhost/a.jpg", "https://intranet/a.jpg", "https://127.0.0.1/a.jpg", "https://10.0.0.5/a.jpg", "https://169.254.1.1/a.jpg", "https://[::1]/a.jpg", "https://u@example.com/a.jpg", "https://a.local/a.jpg", "https://example.com/../a.jpg"] {
            assert!(!public_https(url), "{url}");
        }
    }
}

