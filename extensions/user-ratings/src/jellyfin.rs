//! The item of larafin's API that the ratings read: as the signed-in user.

use larafin_sdk::{Request, host};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    #[serde(rename = "Type")]
    pub kind: String,
}

pub fn item(id: &str) -> Result<Item, String> {
    host::api(&Request::get(&format!("/Items/{id}")))?.parse()
}

/// Writes the note as the item's Jellyfin rating, `None` clearing it: the user's own data, as continue-watching does.
pub fn set_rating(id: &str, stars: Option<u8>) -> Result<(), String> {
    let response = host::api(&rating_request(id, stars))?;
    if (200..300).contains(&response.status) { Ok(()) } else { Err(format!("status {}", response.status)) }
}

/// A removal is a DELETE of the rating: the server's UserData write cannot send a null.
fn rating_request(id: &str, stars: Option<u8>) -> Request {
    match stars {
        Some(stars) => Request::post_json(&format!("/UserItems/{id}/UserData"), &json!({ "Rating": stars })),
        None => Request { method: "DELETE".into(), ..Request::get(&format!("/UserItems/{id}/Rating")) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_written_as_the_rating_and_a_removal_deletes_it() {
        let body = |stars| serde_json::from_slice::<serde_json::Value>(&rating_request("abc", stars).body).unwrap();
        assert_eq!(rating_request("abc", Some(7)).path, "/UserItems/abc/UserData");
        assert_eq!(body(Some(7))["Rating"], 7);
        assert_eq!(rating_request("abc", None).method, "DELETE");
        assert_eq!(rating_request("abc", None).path, "/UserItems/abc/Rating");
    }
}
