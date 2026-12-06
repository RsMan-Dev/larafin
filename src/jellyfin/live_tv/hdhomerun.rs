//! HDHomeRun devices: `lineup.json` lists the channels a device tunes, `discover.json` tells how many tuners it has.

use serde::Deserialize;

use super::guide::fetch;
use super::m3u::TunerChannel;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    guide_number: String,
    guide_name: String,
    #[serde(rename = "URL")]
    url: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Device {
    tuner_count: i32,
}

pub async fn lineup(base: &str) -> laravel::Result<Vec<TunerChannel>> {
    parse_lineup(&fetch(&format!("{}/lineup.json", base.trim_end_matches('/'))).await?)
}

/// The tuner count a device reports in `discover.json`.
pub async fn tuner_count(base: &str) -> laravel::Result<i32> {
    let device: Device = serde_json::from_str(&fetch(&format!("{}/discover.json", base.trim_end_matches('/'))).await?).map_err(|_| laravel::abort(502))?;
    Ok(device.tuner_count)
}

fn parse_lineup(json: &str) -> laravel::Result<Vec<TunerChannel>> {
    let entries: Vec<Entry> = serde_json::from_str(json).map_err(|_| laravel::abort(502))?;
    Ok(entries.into_iter().map(|e| TunerChannel { tvg_id: None, name: e.guide_name, number: Some(e.guide_number), logo: None, group: None, url: e.url }).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_lineup() {
        let channels = super::parse_lineup(r#"[{"GuideNumber":"5.1","GuideName":"WXYZ","URL":"http://192.168.1.9:5004/auto/v5.1"}]"#).unwrap();
        assert_eq!((channels[0].number.as_deref(), channels[0].name.as_str(), channels[0].url.as_str()), (Some("5.1"), "WXYZ", "http://192.168.1.9:5004/auto/v5.1"));
    }
}
