use std::borrow::Cow;
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

use laravel::db::{self, Decode, Nullable, Row, Value};
use laravel::model::__Json;
use schemars::JsonSchema;
use serde::de::{DeserializeOwned, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

/// A JSON column that keeps the stored text and parses it on first read, so a list pays only for the fields it shows.
#[derive(Clone, Debug)]
pub struct LazyJson<T> {
    text: String,
    value: OnceLock<T>,
}

impl<T: Default> Default for LazyJson<T> {
    fn default() -> Self {
        Self::from(T::default())
    }
}

impl<T> From<T> for LazyJson<T> {
    fn from(value: T) -> Self {
        Self { text: String::new(), value: OnceLock::from(value) }
    }
}

impl<T> From<db::Json<T>> for LazyJson<T> {
    fn from(json: db::Json<T>) -> Self {
        Self::from(json.0)
    }
}

impl<T: DeserializeOwned + Default> LazyJson<T> {
    pub fn value(&self) -> &T {
        // A corrupt cell must not fail the request that reads it, so it reads as empty and is logged once.
        self.value.get_or_init(|| {
            serde_json::from_str(&self.text).unwrap_or_else(|error| {
                tracing::warn!(%error, "stored JSON column unreadable, read as empty");
                T::default()
            })
        })
    }

    /// The value as a view `B` borrowing the stored text, else built by `from_value` from the value. The text is kept
    /// until a write, so it always reads as the value does; a corrupt text falls back to the value, read as empty.
    pub fn borrow<'a, B: Deserialize<'a>>(&'a self, from_value: impl FnOnce(&'a T) -> B) -> B {
        match serde_json::from_str(&self.text) {
            Ok(view) => view,
            Err(_) => from_value(self.value()),
        }
    }
}

impl<T: DeserializeOwned + Default> Deref for LazyJson<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value()
    }
}

impl<T: DeserializeOwned + Default> DerefMut for LazyJson<T> {
    fn deref_mut(&mut self) -> &mut T {
        let _ = self.value();
        self.text.clear();
        self.value.get_mut().expect("parsed just above")
    }
}

impl<T: PartialEq + DeserializeOwned + Default> PartialEq for LazyJson<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value() == other.value()
    }
}

impl<T: Serialize + DeserializeOwned + Default> Serialize for LazyJson<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match (self.value.get(), serde_json::from_str::<&RawValue>(&self.text)) {
            // MessagePack for an extension: the stored text is written straight into it, without building `T`.
            (None, Ok(raw)) if larafin_json::binary() => serde_transcode::Transcoder::new(&mut serde_json::Deserializer::from_str(raw.get())).serialize(serializer),
            (None, Ok(raw)) => raw.serialize(serializer),
            _ => self.value().serialize(serializer),
        }
    }
}

impl<'de, T> Deserialize<'de> for LazyJson<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self { text: Box::<RawValue>::deserialize(deserializer)?.get().to_owned(), value: OnceLock::new() })
    }
}

impl<T> Decode for LazyJson<T> {
    fn decode(row: &Row, index: usize) -> laravel::Result<Self> {
        Ok(Self { text: String::decode(row, index)?, value: OnceLock::new() })
    }
}

impl<T: Serialize> Nullable for LazyJson<T> {
    fn null() -> Value<'static> {
        Value::Json(None)
    }
}

impl<T: Serialize + DeserializeOwned + Default> From<LazyJson<T>> for Value<'_> {
    fn from(value: LazyJson<T>) -> Self {
        Self::json(value.value())
    }
}

impl<T: Serialize + DeserializeOwned + Default> From<&LazyJson<T>> for Value<'_> {
    fn from(value: &LazyJson<T>) -> Self {
        Self::json(value.value())
    }
}

impl<T> __Json for LazyJson<T> {}

/// A string read from JSON: borrowed from the stored text unless it holds an escape, which makes it owned.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, JsonSchema)]
pub struct Text<'a>(Cow<'a, str>);

impl<'a> Text<'a> {
    pub fn borrowed(text: &'a str) -> Self {
        Self(Cow::Borrowed(text))
    }
}

impl Deref for Text<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl Serialize for Text<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Text<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextVisitor;

        impl<'de> Visitor<'de> for TextVisitor {
            type Value = Cow<'de, str>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string")
            }

            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E> {
                Ok(Cow::Borrowed(v))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
                Ok(Cow::Owned(v.to_owned()))
            }
        }

        deserializer.deserialize_str(TextVisitor).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::{LazyJson, Text};
    use laravel::db::Value;
    use std::borrow::Cow;

    #[test]
    fn writes_the_value_as_json_does() {
        let lazy: LazyJson<Vec<String>> = LazyJson::from(vec!["a".to_owned()]);
        assert_eq!(lazy.len(), 1);
        assert_eq!(<Value as From<&LazyJson<Vec<String>>>>::from(&lazy), Value::json(lazy.value()));
        let read = LazyJson::<Vec<String>> { text: r#"["x","y"]"#.to_owned(), value: Default::default() };
        assert_eq!(read.value(), &vec!["x".to_owned(), "y".to_owned()]);
        assert_eq!(<Value as From<LazyJson<Vec<String>>>>::from(read), Value::json(vec!["x".to_owned(), "y".to_owned()]));
        let corrupt = LazyJson::<Vec<String>> { text: "{not json".to_owned(), value: Default::default() };
        assert!(corrupt.is_empty());
    }

    #[test]
    fn borrows_text_and_owns_only_escaped_strings() {
        let read = LazyJson::<Vec<String>> { text: r#"["a\"b","c"]"#.to_owned(), value: Default::default() };
        let view: Vec<Text> = read.borrow(|v| v.iter().map(|s| Text::borrowed(s)).collect());
        assert_eq!(view.iter().map(|t| &**t).collect::<Vec<_>>(), ["a\"b", "c"]);
        assert!(matches!(view[0].0, Cow::Owned(_)));
        assert!(matches!(view[1].0, Cow::Borrowed(_)));
        let built = LazyJson::from(vec!["x".to_owned()]);
        let view: Vec<Text> = built.borrow(|v| v.iter().map(|s| Text::borrowed(s)).collect());
        assert!(matches!(view[0].0, Cow::Borrowed("x")));
        let corrupt = LazyJson::<Vec<String>> { text: "{not json".to_owned(), value: Default::default() };
        assert!(corrupt.borrow(|v| v.iter().map(|s| Text::borrowed(s)).collect::<Vec<_>>()).is_empty());
    }
}
