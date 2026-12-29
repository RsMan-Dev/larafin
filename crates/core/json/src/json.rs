use laravel::axum::body::Body;
use laravel::axum::extract::FromRequest;
use laravel::http::{IntoResponse, Response};
use laravel::validation::FromInput;
use serde::Serialize;

#[allow(clippy::disallowed_types)]
use laravel::http::Json as Framework;

/// `Json`, which answers MessagePack when an extension calls the route in process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[must_use = "a response does nothing unless it's returned"]
pub struct Json<T>(pub T);

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        msgpack(&self.0).unwrap_or_else(|| Framework(self.0).into_response())
    }
}

tokio::task_local! {
    /// Set by `negotiate` for a request that accepts MessagePack.
    pub static BINARY: bool;
}

/// Whether the route answers a client that asked for MessagePack.
pub fn binary() -> bool {
    BINARY.try_with(|b| *b).unwrap_or(false)
}

/// Lets any client ask for MessagePack instead of JSON: `Json`, `Scoped` and the stored JSON columns write it directly.
#[laravel::http::middleware]
pub async fn negotiate(request: laravel::prelude::Request, next: laravel::http::Next) -> laravel::prelude::Response {
    let wants = request.headers().get_all(http::header::ACCEPT).iter().any(|v| v.to_str().is_ok_and(|v| v.contains("application/msgpack")));
    let mut response = BINARY.scope(wants, next.run(request)).await;
    let typed = response.headers().get(http::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json") || v.starts_with("application/msgpack"));
    // The same URL answers in either format: a cache must keep them apart.
    if typed {
        response.headers_mut().append(http::header::VARY, http::HeaderValue::from_static("accept"));
    }
    response
}

/// `value` as MessagePack when the route answers in binary, with the same shape as its JSON: field names, and the
/// human-readable forms (ids, dates) its types pick for JSON.
pub fn msgpack<T: Serialize + ?Sized>(value: &T) -> Option<Response> {
    if !binary() {
        return None;
    }
    let mut bytes = Vec::new();
    value.serialize(&mut rmp_serde::Serializer::new(&mut bytes).with_struct_map().with_human_readable()).ok()?;
    Some(([("content-type", "application/msgpack")], bytes).into_response())
}

#[allow(clippy::disallowed_types)] // the one place that wraps the framework's extractor
impl<S: Send + Sync, T: FromInput> FromRequest<S> for Json<T> {
    type Rejection = <Framework<T> as FromRequest<S>>::Rejection;

    async fn from_request(request: http::Request<Body>, state: &S) -> Result<Self, Self::Rejection> {
        Framework::<T>::from_request(request, state).await.map(|Framework(value)| Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    async fn body(response: Response) -> Vec<u8> {
        laravel::axum::body::to_bytes(response.into_http().into_body(), usize::MAX).await.unwrap().to_vec()
    }

    #[derive(Serialize)]
    struct Named {
        #[serde(rename = "Name")]
        name: &'static str,
    }

    #[test]
    fn binary_is_off_outside_any_scope() {
        assert!(!binary());
    }

    #[test]
    fn msgpack_answers_nothing_outside_a_scope() {
        assert!(msgpack(&json!({"Name": "x"})).is_none());
    }

    #[test]
    fn msgpack_answers_nothing_inside_a_scope_that_is_not_binary() {
        assert!(BINARY.sync_scope(false, || msgpack(&json!({"Name": "x"}))).is_none());
    }

    #[tokio::test]
    async fn msgpack_answers_with_its_own_content_type_when_binary_was_asked() {
        let response = BINARY.scope(true, async { msgpack(&json!({"Name": "x"})) }).await.unwrap();
        assert_eq!(response.headers()["content-type"], "application/msgpack");
    }

    #[tokio::test]
    async fn msgpack_keeps_the_field_names_as_map_keys() {
        let response = BINARY.scope(true, async { msgpack(&Named { name: "x" }) }).await.unwrap();
        assert_eq!(rmp_serde::from_slice::<Value>(&body(response).await).unwrap(), json!({"Name": "x"}));
    }

    #[tokio::test]
    async fn msgpack_of_an_empty_list_is_the_empty_array() {
        let response = BINARY.scope(true, async { msgpack(&Vec::<u8>::new()) }).await.unwrap();
        assert_eq!(body(response).await, [0x90]);
    }

    #[tokio::test]
    async fn msgpack_of_no_value_is_nil() {
        let response = BINARY.scope(true, async { msgpack(&Option::<u8>::None) }).await.unwrap();
        assert_eq!(body(response).await, [0xc0]);
    }

    #[tokio::test]
    async fn json_answers_json_outside_any_scope() {
        let response = Json(json!({"Name": "x"})).into_response();
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(serde_json::from_slice::<Value>(&body(response).await).unwrap(), json!({"Name": "x"}));
    }

    #[tokio::test]
    async fn json_answers_messagepack_inside_a_binary_scope() {
        let response = BINARY.scope(true, async { Json(json!({"Name": "x"})).into_response() }).await;
        assert_eq!(response.headers()["content-type"], "application/msgpack");
        assert_eq!(rmp_serde::from_slice::<Value>(&body(response).await).unwrap(), json!({"Name": "x"}));
    }

    #[tokio::test]
    async fn binary_is_off_again_after_its_scope_ends() {
        BINARY.scope(true, async {}).await;
        assert!(!binary());
    }
}
