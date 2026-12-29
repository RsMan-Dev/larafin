//! A JSON response serialized within a view, so the models it holds write the fields that view shows.

use aide::generate::GenContext;
use aide::openapi::{Operation, Response as Answer, StatusCode};
use laravel::http::{IntoResponse, Response};
use larafin_json::Json;
use schemars::JsonSchema;
use serde::Serialize;

use larafin_openapi::Output;

/// A view `#[serialize_extension]` gives its models while they serialize.
pub trait Scope {
    fn scope<R>(&self, f: impl FnOnce() -> R) -> R;
}

/// Two views at once, the first outermost.
impl<A: Scope, B: Scope> Scope for (A, B) {
    fn scope<R>(&self, f: impl FnOnce() -> R) -> R {
        self.0.scope(|| self.1.scope(f))
    }
}

/// `value` as JSON, its models serialized within `view`.
pub struct Scoped<V, T>(pub V, pub T);

impl<V: Scope, T: Serialize> IntoResponse for Scoped<V, T> {
    fn into_response(self) -> Response {
        let Self(view, value) = self;
        if let Some(binary) = view.scope(|| larafin_json::msgpack(&value)) {
            return binary;
        }
        view.scope(|| Json(value).into_response())
    }
}

/// Described as the `Json<T>` it answers with.
impl<V, T: JsonSchema> Output for Scoped<V, T> {
    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
        Json::<T>::operation_response(ctx, operation)
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Vec<(Option<StatusCode>, Answer)> {
        Json::<T>::inferred_responses(ctx, operation)
    }
}
