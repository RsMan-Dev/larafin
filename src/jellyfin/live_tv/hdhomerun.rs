//! HDHomeRun devices: `lineup.json` lists the channels a device tunes, `discover.json` tells how many tuners it has.

use std::time::Duration;

use serde::Deserialize;

use super::guide::fetch;
use larafin_m3u::TunerChannel;
use crate::jellyfin::configuration::TunerHostInfo;

/// Jellyfin's discovery packet: type 2 (discover request), any device type, any device id, then its CRC32.
const DISCOVER: [u8; 20] = [0, 2, 0, 12, 1, 4, 255, 255, 255, 255, 2, 4, 255, 255, 255, 255, 115, 204, 125, 143];

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    guide_number: String,
    guide_name: String,
    #[serde(rename = "URL")]
    url: String,
    /// `1` or `true` on the channels starred on the device.
    #[serde(default)]
    favorite: serde_json::Value,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Device {
    #[serde(default)]
    tuner_count: i32,
    #[serde(rename = "DeviceID", default)]
    device_id: Option<String>,
    #[serde(default)]
    friendly_name: Option<String>,
}

/// The channels of the device; `favorites_only` keeps the starred ones, as Jellyfin's `ImportFavoritesOnly`.
pub async fn lineup(base: &str, favorites_only: bool) -> laravel::Result<Vec<TunerChannel>> {
    parse_lineup(&fetch(&format!("{}/lineup.json", base.trim_end_matches('/'))).await?, favorites_only)
}

/// The tuner count a device reports in `discover.json`.
pub async fn tuner_count(base: &str) -> laravel::Result<i32> {
    let device: Device = serde_json::from_str(&fetch(&format!("{}/discover.json", base.trim_end_matches('/'))).await?).map_err(|_| laravel::abort(502))?;
    Ok(device.tuner_count)
}

/// The devices answering a broadcast on UDP 65001 within 3 s, as Jellyfin's `DiscoverDevices`, named by their `discover.json`.
pub async fn discover() -> Vec<TunerHostInfo> {
    let mut ips = Vec::new();
    if let Ok(socket) = tokio::net::UdpSocket::bind(("0.0.0.0", 0)).await
        && socket.set_broadcast(true).is_ok()
        && socket.send_to(&DISCOVER, ("255.255.255.255", 65001)).await.is_ok()
    {
        let (deadline, mut buffer) = (tokio::time::Instant::now() + Duration::from_secs(3), [0u8; 8192]);
        while let Ok(Ok((len, from))) = tokio::time::timeout_at(deadline, socket.recv_from(&mut buffer)).await {
            // Type 3 is a discover reply; the device is reached at its sender address.
            if len > 13 && buffer[1] == 3 && !ips.contains(&from.ip()) {
                ips.push(from.ip());
            }
        }
    }
    let mut found = Vec::new();
    for ip in ips {
        let url = format!("http://{ip}");
        let device = fetch(&format!("{url}/discover.json")).await.ok().and_then(|json| serde_json::from_str::<Device>(&json).ok());
        let (device_id, friendly_name, tuner_count) = device.map_or((None, None, None), |d| (d.device_id, d.friendly_name, Some(d.tuner_count)));
        found.push(TunerHostInfo { type_: Some("hdhomerun".into()), url: Some(url), device_id, friendly_name, tuner_count, ..Default::default() });
    }
    found
}

pub fn parse_lineup(json: &str, favorites_only: bool) -> laravel::Result<Vec<TunerChannel>> {
    let entries: Vec<Entry> = serde_json::from_str(json).map_err(|_| laravel::abort(502))?;
    Ok(entries.into_iter().filter(|e| !favorites_only || matches!(e.favorite, serde_json::Value::Bool(true)) || e.favorite == 1).map(|e| TunerChannel { tvg_id: None, name: e.guide_name, number: Some(e.guide_number), logo: None, group: None, url: e.url }).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_lineup() {
        let channels = super::parse_lineup(r#"[{"GuideNumber":"5.1","GuideName":"WXYZ","URL":"http://192.168.1.9:5004/auto/v5.1"}]"#, false).unwrap();
        assert_eq!((channels[0].number.as_deref(), channels[0].name.as_str(), channels[0].url.as_str()), (Some("5.1"), "WXYZ", "http://192.168.1.9:5004/auto/v5.1"));
    }

    #[test]
    fn favorites_only_keeps_the_starred_channels() {
        let json = r#"[{"GuideNumber":"5.1","GuideName":"A","URL":"u1","Favorite":1},{"GuideNumber":"6.1","GuideName":"B","URL":"u2"}]"#;
        assert_eq!(super::parse_lineup(json, false).unwrap().len(), 2);
        assert_eq!(super::parse_lineup(json, true).unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["A"]);
    }
}
