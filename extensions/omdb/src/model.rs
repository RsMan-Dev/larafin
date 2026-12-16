use serde::Deserialize;
use serde_json::{Value, json};

use crate::Brief;

/// The fields of OMDb's answer that the extension reads; `Response` is "True" or "False".
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Answer {
    pub response: String,
    pub error: Option<String>,
    pub title: Option<String>,
    #[serde(rename = "imdbID")]
    pub imdb_id: Option<String>,
    #[serde(rename = "imdbRating")]
    pub imdb_rating: Option<String>,
    pub metascore: Option<String>,
    pub ratings: Vec<Rating>,
    pub rated: Option<String>,
    pub plot: Option<String>,
    pub year: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Rating {
    source: String,
    value: String,
}

pub fn parse(body: &[u8]) -> Result<Answer, String> {
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

/// The item fields OMDb provides: a missing year is filled, an existing one is kept.
pub fn fields(answer: &Answer, item: &Brief, fill_overview: bool) -> Value {
    let mut fields = json!({
        "CommunityRating": known(&answer.imdb_rating).and_then(|rating| rating.parse::<f64>().ok()).filter(|rating| (0.0..=10.0).contains(rating)),
        "CriticRating": critic(answer),
        "OfficialRating": item.official_rating.is_none().then(|| known(&answer.rated)).flatten(),
        "ProductionYear": item.production_year.is_none().then(|| known(&answer.year).and_then(year)).flatten(),
        "Overview": fill_overview.then(|| known(&answer.plot)).flatten(),
        "ProviderIds": known(&answer.imdb_id).map(|id| json!({ "Imdb": id })),
    });
    if let Some(map) = fields.as_object_mut() {
        map.retain(|_, value| !value.is_null());
    }
    fields
}

/// Rotten Tomatoes' percentage, else Metacritic's score, else Metascore; 0 to 100.
fn critic(answer: &Answer) -> Option<f64> {
    let score = |source: &str| answer.ratings.iter().find(|rating| rating.source == source).and_then(|rating| rating.value.split(['%', '/']).next()?.parse::<f64>().ok());
    score("Rotten Tomatoes").or_else(|| score("Metacritic")).or_else(|| known(&answer.metascore)?.parse().ok()).filter(|score| (0.0..=100.0).contains(score))
}

/// The first year of "2010" or "2010–2014".
fn year(text: &str) -> Option<i32> {
    text.split(|c: char| !c.is_ascii_digit()).find(|part| !part.is_empty())?.parse().ok()
}

/// The value OMDb gives, or none when it writes N/A.
fn known(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty() && *text != "N/A")
}

/// Titles compared without case, spaces and punctuation.
pub fn same_title(found: Option<&str>, name: &str) -> bool {
    let normal = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    found.is_some_and(|found| normal(found) == normal(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief(json: &str) -> Brief {
        serde_json::from_str(json).unwrap()
    }

    const HEAT: &str = r#"{"Response":"True","Title":"Heat","Year":"1995","Rated":"R","Metascore":"76","imdbRating":"8.3",
        "imdbID":"tt0113277","Plot":"A cop and a thief.","Ratings":[{"Source":"Internet Movie Database","Value":"8.3/10"},
        {"Source":"Rotten Tomatoes","Value":"87%"},{"Source":"Metacritic","Value":"76/100"}]}"#;

    #[test]
    fn ratings_and_ids_are_read() {
        let value = fields(&parse(HEAT.as_bytes()).unwrap(), &brief(r#"{"Name":"Heat","Type":"Movie"}"#), false);
        assert_eq!(value, json!({ "CommunityRating": 8.3, "CriticRating": 87.0, "OfficialRating": "R", "ProductionYear": 1995, "ProviderIds": { "Imdb": "tt0113277" } }));
    }

    #[test]
    fn an_existing_official_rating_is_kept() {
        let answer = parse(HEAT.as_bytes()).unwrap();
        assert_eq!(fields(&answer, &brief(r#"{"Name":"Heat","Type":"Movie","OfficialRating":"PG-13"}"#), false).get("OfficialRating"), None);
        assert_eq!(fields(&answer, &brief(r#"{"Name":"Heat","Type":"Movie"}"#), false)["OfficialRating"], "R");
    }

    #[test]
    fn na_values_are_left_out() {
        let answer = parse(br#"{"Response":"True","Year":"N/A","Rated":"N/A","imdbRating":"N/A","Metascore":"N/A","Ratings":[],"imdbID":"tt1"}"#).unwrap();
        assert_eq!(fields(&answer, &brief(r#"{"Name":"X","Type":"Series"}"#), true), json!({ "ProviderIds": { "Imdb": "tt1" } }));
    }

    #[test]
    fn year_with_a_dash_gives_the_first_year() {
        let answer = parse(br#"{"Response":"True","Year":"2010\u20132014","imdbID":"tt2"}"#).unwrap();
        assert_eq!(fields(&answer, &brief(r#"{"Name":"X","Type":"Series"}"#), false)["ProductionYear"], 2010);
        assert_eq!(fields(&answer, &brief(r#"{"Name":"X","Type":"Series","ProductionYear":2012}"#), false).get("ProductionYear"), None);
    }

    #[test]
    fn rotten_tomatoes_then_metacritic_then_metascore() {
        let only_metacritic = parse(br#"{"Response":"True","Metascore":"50","Ratings":[{"Source":"Metacritic","Value":"74/100"}]}"#).unwrap();
        assert_eq!(critic(&only_metacritic), Some(74.0));
        let only_metascore = parse(br#"{"Response":"True","Metascore":"68"}"#).unwrap();
        assert_eq!(critic(&only_metascore), Some(68.0));
        let rotten = parse(br#"{"Response":"True","Metascore":"50","Ratings":[{"Source":"Rotten Tomatoes","Value":"91%"},{"Source":"Metacritic","Value":"74/100"}]}"#).unwrap();
        assert_eq!(critic(&rotten), Some(91.0));
    }

    #[test]
    fn overview_only_when_asked() {
        let answer = parse(HEAT.as_bytes()).unwrap();
        let item = brief(r#"{"Name":"Heat","Type":"Movie","ProductionYear":1995}"#);
        assert_eq!(fields(&answer, &item, false).get("Overview"), None);
        assert_eq!(fields(&answer, &item, true)["Overview"], "A cop and a thief.");
    }

    #[test]
    fn title_fallback_needs_the_same_title() {
        assert!(same_title(Some("Heat"), "heat!"));
        assert!(!same_title(Some("Heat 2"), "Heat"));
        assert!(!same_title(None, "Heat"));
    }
}
