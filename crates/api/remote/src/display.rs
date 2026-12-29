use std::collections::BTreeMap;

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_db::User;

use crate::commands::{General, command};

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MessageInput {
    #[schemars(extend("default" = ""))]
    header: Option<String>,
    text: String,
    timeout_ms: Option<i64>,
}

/// `POST /sessions/{id}/message`
pub async fn message(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Valid(input): Valid<MessageInput>) -> laravel::Result<NoContent> {
    let header = input.header.filter(|h| !h.trim().is_empty()).unwrap_or_else(|| "Message from Server".into());
    let mut arguments = BTreeMap::from([("Header".to_owned(), header), ("Text".to_owned(), input.text)]);
    if let Some(ms) = input.timeout_ms {
        arguments.insert("TimeoutMs".into(), ms.to_string());
    }
    command(&me, &session, "GeneralCommand", General { name: "DisplayMessage".into(), arguments }).await
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewingQuery {
    item_type: String,
    item_id: String,
    item_name: String,
}

/// `POST /sessions/{id}/viewing`: asks the session to show an item.
pub async fn viewing(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Query(q): Query<ViewingQuery>) -> laravel::Result<NoContent> {
    let arguments = BTreeMap::from([("ItemId".to_owned(), q.item_id), ("ItemName".to_owned(), q.item_name), ("ItemType".to_owned(), q.item_type)]);
    command(&me, &session, "GeneralCommand", General { name: "DisplayContent".into(), arguments }).await
}
