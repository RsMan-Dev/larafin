//! Bodies no schema can tell, described by their media type, as Jellyfin's spec does. A handler
//! says what it answers or reads with `UseApi`: `UseApi<Response, Image>`, `UseApi<Bytes, Image>`.

use aide::generate::GenContext;
use aide::openapi::{MediaType, Operation, RequestBody, Response, SchemaObject, StatusCode};
use aide::operation::set_body;

use larafin_openapi::{Input, Output};

/// The body as a string schema, `binary` when `format` says so.
pub(crate) fn media(ctx: &mut GenContext, format: &str) -> MediaType {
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

        impl Output for $name {
            fn operation_response(ctx: &mut GenContext, _: &mut Operation) -> Option<Response> {
                Some(Response { description: "Success".into(), content: [($type.into(), media(ctx, $format))].into(), ..Default::default() })
            }

            fn inferred_responses(ctx: &mut GenContext, operation: &mut Operation) -> Vec<(Option<StatusCode>, Response)> {
                Self::operation_response(ctx, operation).map(|r| (Some(StatusCode::Code(200)), r)).into_iter().collect()
            }
        }

        impl Input for $name {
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
