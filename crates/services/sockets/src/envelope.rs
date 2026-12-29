//! The envelope of every message a socket sends.

use serde::Serialize;

/// The envelope of every message; `data` is a struct with PascalCase keys.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Message<T: Serialize> {
    message_type: String,
    message_id: String,
    data: T,
}

/// The text of one message of kind `kind`, with a fresh id: what a socket sends to its client.
pub fn message(kind: &str, data: impl Serialize) -> String {
    envelope(kind, &laravel::str::uuid().simple().to_string(), data)
}

/// The same, with the id given: the id is the only part of a message that is not the same each time.
fn envelope(kind: &str, id: &str, data: impl Serialize) -> String {
    serde_json::to_string(&Message { message_type: kind.to_owned(), message_id: id.to_owned(), data }).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::envelope;

    #[test]
    fn envelope_is_the_json_text_of_the_type_id_and_data() {
        let text = envelope("Play", "0f8e", json!({ "ItemIds": ["a"], "PlayCommand": "PlayNow" }));

        assert_eq!(text, r#"{"MessageType":"Play","MessageId":"0f8e","Data":{"ItemIds":["a"],"PlayCommand":"PlayNow"}}"#);
    }

    #[test]
    fn envelope_carries_unit_data_as_null() {
        let text = envelope("KeepAlive", "0f8e", ());

        assert_eq!(text, r#"{"MessageType":"KeepAlive","MessageId":"0f8e","Data":null}"#);
    }

    #[test]
    fn message_gives_each_message_its_own_id() {
        let first = super::message("Sessions", 1);
        let second = super::message("Sessions", 1);

        assert_ne!(first, second);
    }
}
