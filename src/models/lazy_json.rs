use std::ops::Deref;
use std::sync::OnceLock;

use laravel::db::{self, Decode, Nullable, Row, Value};
use laravel::model::__Json;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A JSON column that keeps the stored text and parses it on first read, so a list pays only for the fields it shows.
#[derive(Clone, Debug)]
pub struct LazyJson<T> {
    text: String,
    value: OnceLock<T>,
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
}

impl<T: DeserializeOwned + Default> Deref for LazyJson<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value()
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

#[cfg(test)]
mod tests {
    use super::LazyJson;
    use laravel::db::Value;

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
}
