//! What Schedules Direct answers, as its JSON names it: the lineup, the day schedules, the programme details and the artwork index.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Lineup {
    #[serde(default)]
    pub(crate) map: Vec<Map>,
    #[serde(default)]
    pub(crate) stations: Vec<Station>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Map {
    #[serde(rename = "stationID")]
    pub(crate) station_id: String,
    pub(crate) channel: Option<String>,
    pub(crate) logical_channel_number: Option<String>,
    #[serde(default)]
    pub(crate) atsc_major: i64,
    #[serde(default)]
    pub(crate) atsc_minor: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Station {
    #[serde(rename = "stationID")]
    pub(crate) station_id: String,
    pub(crate) name: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Headend {
    #[serde(default)]
    pub(crate) lineups: Vec<LineupInfo>,
}

#[derive(Deserialize)]
pub(crate) struct LineupInfo {
    pub(crate) lineup: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) uri: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Token {
    pub(crate) message: Option<String>,
    pub(crate) token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Day {
    pub(crate) code: Option<i64>,
    #[serde(default)]
    pub(crate) programs: Vec<ScheduledProgram>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScheduledProgram {
    #[serde(rename = "programID")]
    pub(crate) program_id: Option<String>,
    pub(crate) air_date_time: Option<String>,
    #[serde(default)]
    pub(crate) duration: i64,
    pub(crate) new: Option<bool>,
    pub(crate) live_tape_delay: Option<String>,
    #[serde(default)]
    pub(crate) premiere: bool,
    pub(crate) is_premiere_or_finale: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShowImages {
    #[serde(rename = "programID")]
    pub(crate) program_id: Option<String>,
    pub(crate) code: Option<i64>,
    #[serde(default)]
    pub(crate) data: Vec<Image>,
}

#[derive(Deserialize)]
pub(crate) struct Image {
    pub(crate) uri: Option<String>,
    pub(crate) width: Option<String>,
    pub(crate) height: Option<String>,
    pub(crate) text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Details {
    #[serde(rename = "programID")]
    pub(crate) program_id: String,
    pub(crate) code: Option<i64>,
    #[serde(default)]
    pub(crate) has_image_artwork: bool,
    #[serde(default)]
    pub(crate) titles: Vec<Title>,
    pub(crate) episode_title150: Option<String>,
    pub(crate) descriptions: Option<Descriptions>,
    pub(crate) original_air_date: Option<String>,
    #[serde(default)]
    pub(crate) genres: Vec<String>,
    #[serde(default)]
    pub(crate) metadata: Vec<Metadata>,
    #[serde(default)]
    pub(crate) content_rating: Vec<ContentRating>,
    pub(crate) entity_type: Option<String>,
    pub(crate) audience: Option<String>,
    pub(crate) movie: Option<Movie>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Title {
    pub(crate) title120: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Descriptions {
    #[serde(default)]
    pub(crate) description100: Vec<Text>,
    #[serde(default)]
    pub(crate) description1000: Vec<Text>,
}

#[derive(Deserialize)]
pub(crate) struct Text {
    pub(crate) description: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Metadata {
    #[serde(rename = "Gracenote")]
    pub(crate) gracenote: Option<Gracenote>,
}

#[derive(Deserialize)]
pub(crate) struct Gracenote {
    pub(crate) season: Option<i32>,
    pub(crate) episode: Option<i32>,
}

#[derive(Deserialize)]
pub(crate) struct ContentRating {
    pub(crate) code: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Movie {
    pub(crate) year: Option<String>,
}
