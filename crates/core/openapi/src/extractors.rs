//! Descriptions of laravel's extractors and responses, told the way aide tells axum's. `Json<T>`
//! and `Query<T>` are described by aide's own impls for axum's, since they wrap them.

use std::marker::PhantomData;

use aide::generate::GenContext;
use aide::openapi::{Operation, Response as Answer, StatusCode};
use laravel::auth::{Auth, Authenticatable, Authenticated};
use laravel::axum::extract::{FromRequest, FromRequestParts, Request as AxumRequest};
use laravel::axum::http::request::Parts;
use laravel::config::Section;
use laravel::container::Inject;
use laravel::http::sse::EventStream;
use larafin_json::Json;
use laravel::http::{Created, Download, File, IntoResponse, JsonStream, NoContent, Query, QueryInput, Redirect, Request, RequestId, Streamed};
use laravel::routing::{Bound, Params};
use laravel::session::Session;
use laravel::validation::{Valid, ValidRequest, ValidatesRequest};
use laravel::view::{Html, View};
use schemars::JsonSchema;

use crate::document::PARAMS;
use crate::{Input, Output};

type Responses = Vec<(Option<StatusCode>, Answer)>;

/// aide's way to describe a body or a response as another type: `T` is read or answers, `A` is described.
pub struct UseApi<T, A>(pub T, pub PhantomData<A>);

impl<T, A> UseApi<T, A> {
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T, A> From<T> for UseApi<T, A> {
    fn from(value: T) -> Self {
        Self(value, PhantomData)
    }
}

impl<T: IntoResponse, A> IntoResponse for UseApi<T, A> {
    fn into_response(self) -> laravel::http::Response {
        self.0.into_response()
    }
}

impl<T, A: Input> Input for UseApi<T, A> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        A::operation_input(ctx, operation);
    }

    fn inferred_early_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        A::inferred_early_responses(ctx, operation)
    }
}

impl<T, A: Output> Output for UseApi<T, A> {
    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
        A::operation_response(ctx, operation)
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        A::inferred_responses(ctx, operation)
    }
}

impl<T, A, S: Send + Sync> FromRequestParts<S> for UseApi<T, A>
where
    T: FromRequestParts<S>,
{
    type Rejection = T::Rejection;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(T::from_request_parts(parts, state).await?, PhantomData))
    }
}

impl<T, A, S: Send + Sync> FromRequest<S> for UseApi<T, A>
where
    T: FromRequest<S>,
{
    type Rejection = T::Rejection;

    async fn from_request(req: AxumRequest, state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(T::from_request(req, state).await?, PhantomData))
    }
}

/// Extractors that read nothing a client sends on purpose, such as the session or the user.
impl<U: Authenticatable> Input for Auth<U> {}
impl<U> Input for Authenticated<U> {}
impl<T> Input for Bound<T> {}
impl<T> Input for Inject<T> {}
impl<T> Input for Section<T> {}
impl Input for Session {}
impl Input for RequestId {}
/// The handler reads the request itself: what it reads is unknown.
impl Input for Request {}
impl Input for laravel::inertia::Inertia {}

impl<T: JsonSchema> Input for Params<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        operation.extensions.insert(PARAMS.into(), T::json_schema(&mut ctx.schema).to_value());
    }
}

impl<T: QueryInput + JsonSchema> Input for Query<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        <laravel::axum::extract::Query<T> as aide::OperationInput>::operation_input(ctx, operation);
    }
}

impl<T: JsonSchema> Input for Json<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        <laravel::axum::Json<T> as aide::OperationInput>::operation_input(ctx, operation);
    }
}

/// A JSON body, or the query string of a `GET`.
impl<T: ValidatesRequest + JsonSchema> Input for Valid<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        <laravel::axum::Json<T> as aide::OperationInput>::operation_input(ctx, operation);
    }
}

impl<T: ValidatesRequest + JsonSchema> Input for ValidRequest<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        <laravel::axum::Json<T> as aide::OperationInput>::operation_input(ctx, operation);
    }
}

impl<T: JsonSchema> Output for Json<T> {
    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
        <laravel::axum::Json<T> as aide::OperationOutput>::operation_response(ctx, operation).map(packed)
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        <laravel::axum::Json<T> as aide::OperationOutput>::inferred_responses(ctx, operation).into_iter().map(|(status, answer)| (status, packed(answer))).collect()
    }
}

/// `Json` answers MessagePack, with the same schema, to a request that accepts `application/msgpack`.
fn packed(mut answer: Answer) -> Answer {
    if let Some(media) = answer.content.get("application/json").cloned() {
        answer.content.insert("application/msgpack".to_owned(), media);
    }
    answer
}

impl<T: JsonSchema> Output for Created<T> {
    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
        <laravel::axum::Json<T> as aide::OperationOutput>::operation_response(ctx, operation)
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        answer(201, Self::operation_response(ctx, operation))
    }
}

impl Output for NoContent {
    fn operation_response(_ctx: &mut GenContext, _operation: &mut Operation) -> Option<Answer> {
        Some(Answer { description: "No Content".into(), ..Default::default() })
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        answer(204, Self::operation_response(ctx, operation))
    }
}

impl Output for Redirect {
    fn operation_response(_ctx: &mut GenContext, _operation: &mut Operation) -> Option<Answer> {
        Some(Answer { description: "Found".into(), ..Default::default() })
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        answer(302, Self::operation_response(ctx, operation))
    }
}

/// `Option` and `Result` describe what their success type does.
impl<T: Input> Input for Option<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        T::operation_input(ctx, operation);
    }
}

impl<T: Output> Output for Option<T> {
    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
        T::operation_response(ctx, operation)
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        T::inferred_responses(ctx, operation)
    }
}

impl<T: Output, E> Output for Result<T, E> {
    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
        T::operation_response(ctx, operation)
    }

    fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
        T::inferred_responses(ctx, operation)
    }
}

fn answer(status: u16, response: Option<Answer>) -> Responses {
    response.map(|response| (Some(StatusCode::Code(status)), response)).into_iter().collect()
}

/// Responses whose body has no shape a schema can tell.
macro_rules! unknown {
    ($($type:ty),*) => {
        $(impl Output for $type {})*
    };
}

unknown!(laravel::http::Response, Html, View, File, Download, Streamed, JsonStream, EventStream, laravel::Error);
unknown!(laravel::inertia::Page);

/// Std types a handler answers with, described as aide describes them.
macro_rules! foreign {
    ($($type:ty),*) => {$(
        impl Output for $type {
            fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Answer> {
                <$type as aide::OperationOutput>::operation_response(ctx, operation)
            }

            fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Responses {
                <$type as aide::OperationOutput>::inferred_responses(ctx, operation)
            }
        }
    )*};
}

foreign!(&'static str, Vec<u8>);

#[cfg(test)]
mod tests {
    use super::*;
    use aide::generate::in_context;

    fn described(responses: Responses) -> Vec<Option<u16>> {
        responses
            .into_iter()
            .map(|(status, _)| match status {
                Some(StatusCode::Code(code)) => Some(code),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_no_content_answer_is_described_as_204() {
        let responses = in_context(|ctx| <NoContent as Output>::inferred_responses(ctx, &mut Operation::default()));
        assert_eq!(described(responses), [Some(204)]);
    }

    #[test]
    fn a_redirect_is_described_as_302() {
        let responses = in_context(|ctx| <Redirect as Output>::inferred_responses(ctx, &mut Operation::default()));
        assert_eq!(described(responses), [Some(302)]);
    }

    #[test]
    fn an_option_describes_what_its_value_answers() {
        let responses = in_context(|ctx| <Option<NoContent> as Output>::inferred_responses(ctx, &mut Operation::default()));
        assert_eq!(described(responses), [Some(204)]);
    }

    #[test]
    fn an_answer_of_unknown_shape_describes_no_response() {
        let responses = in_context(|ctx| <Html as Output>::inferred_responses(ctx, &mut Operation::default()));
        assert!(responses.is_empty());
    }

    #[test]
    fn a_use_api_describes_the_type_it_names() {
        let responses = in_context(|ctx| <UseApi<String, NoContent> as Output>::inferred_responses(ctx, &mut Operation::default()));
        assert_eq!(described(responses), [Some(204)]);
    }

    #[test]
    fn a_use_api_gives_back_the_value_it_wraps() {
        let wrapped: UseApi<u8, NoContent> = UseApi::from(7);
        assert_eq!(wrapped.into_inner(), 7);
    }

    #[test]
    fn a_json_answer_is_described_with_a_msgpack_twin() {
        let answer = in_context(|ctx| <Json<u8> as Output>::operation_response(ctx, &mut Operation::default())).unwrap();
        assert!(answer.content.contains_key("application/json"));
        assert!(answer.content.contains_key("application/msgpack"));
    }

    #[test]
    fn packing_an_answer_without_json_leaves_it_as_it_is() {
        assert!(packed(Answer::default()).content.is_empty());
    }

    #[test]
    fn a_params_input_leaves_its_schema_for_the_path() {
        let mut operation = Operation::default();
        in_context(|ctx| <Params<String> as Input>::operation_input(ctx, &mut operation));
        assert!(operation.extensions.contains_key(PARAMS));
    }

    #[test]
    fn a_session_describes_no_input() {
        let mut operation = Operation::default();
        in_context(|ctx| <Session as Input>::operation_input(ctx, &mut operation));
        assert!(operation.extensions.is_empty() && operation.parameters.is_empty());
    }
}
