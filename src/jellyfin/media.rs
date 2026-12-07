//! Bodies no schema can tell, described by their media type, as Jellyfin's spec does. A handler
//! says what it answers or reads with aide's `UseApi`: `UseApi<Response, Image>`, `UseApi<Bytes, Image>`.

use laravel::openapi::aide::generate::GenContext;
use laravel::openapi::aide::openapi::{MediaType, Operation, RequestBody, Response, SchemaObject, StatusCode};
use laravel::openapi::aide::operation::set_body;
use laravel::openapi::{OperationInput, OperationOutput};

/// The body as a string schema, `binary` when `format` says so.
fn media(ctx: &mut GenContext, format: &str) -> MediaType {
    let mut schema = ctx.schema.subschema_for::<String>();
    if !format.is_empty() {
        schema.insert("format".into(), format.into());
    }
    let schema = SchemaObject { json_schema: schema, external_docs: None, example: None };
    MediaType { schema: Some(schema), ..Default::default() }
}

macro_rules! media {
    ($($name:ident: $type:literal, $format:literal;)*) => {$(
        #[doc = concat!("A `", $type, "` body.")]
        pub struct $name;

        impl OperationOutput for $name {
            type Inner = Self;

            fn operation_response(ctx: &mut GenContext, _: &mut Operation) -> Option<Response> {
                Some(Response { description: "Success".into(), content: [($type.into(), media(ctx, $format))].into(), ..Default::default() })
            }

            fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Vec<(Option<StatusCode>, Response)> {
                Self::operation_response(ctx, operation).map(|r| (Some(StatusCode::Code(200)), r)).into_iter().collect()
            }
        }

        impl OperationInput for $name {
            fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
                let body = RequestBody { content: [($type.into(), media(ctx, $format))].into(), required: true, ..Default::default() };
                set_body(ctx, operation, body);
            }
        }
    )*};
}

media! {
    Image: "image/*", "binary";
    Base64Image: "image/*", "byte";
    Video: "video/*", "binary";
    Audio: "audio/*", "binary";
    Font: "font/*", "binary";
    Bytes: "application/octet-stream", "binary";
    Playlist: "application/x-mpegURL", "binary";
    Css: "text/css", "";
    Text: "text/plain", "";
}
