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

/// The text of one message of kind `kind`, with a fresh id: what a socket sends to its client. None when the data does not
/// serialize, which is logged: nothing is sent, not an empty message the client cannot read.
pub fn message(kind: &str, data: impl Serialize) -> Option<String> {
    envelope(kind, &laravel::str::uuid().simple().to_string(), data)
}

/// The same, with the id given: the id is the only part of a message that is not the same each time.
fn envelope(kind: &str, id: &str, data: impl Serialize) -> Option<String> {
    match serde_json::to_string(&Message { message_type: kind.to_owned(), message_id: id.to_owned(), data }) {
        Ok(text) => Some(text),
        Err(error) => {
            tracing::warn!(%error, kind, "message does not serialize, not sent");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::{Serialize, Serializer};
    use serde_json::json;

    use super::envelope;

    /// Data that does not serialize.
    struct Broken;

    impl Serialize for Broken {
        fn serialize<S: Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
            Err(<S::Error as serde::ser::Error>::custom("broken"))
        }
    }

    #[test]
    fn envelope_is_the_json_text_of_the_type_id_and_data() {
        let text = envelope("Play", "0f8e", json!({ "ItemIds": ["a"], "PlayCommand": "PlayNow" }));

        assert_eq!(text.as_deref(), Some(r#"{"MessageType":"Play","MessageId":"0f8e","Data":{"ItemIds":["a"],"PlayCommand":"PlayNow"}}"#));
    }

    #[test]
    fn envelope_carries_unit_data_as_null() {
        let text = envelope("KeepAlive", "0f8e", ());

        assert_eq!(text.as_deref(), Some(r#"{"MessageType":"KeepAlive","MessageId":"0f8e","Data":null}"#));
    }

    #[test]
    fn data_that_does_not_serialize_gives_no_message() {
        assert_eq!(envelope("Play", "0f8e", Broken), None);
    }

    #[test]
    fn message_gives_each_message_its_own_id() {
        let first = super::message("Sessions", 1);
        let second = super::message("Sessions", 1);

        assert_ne!(first, second);
    }
}
