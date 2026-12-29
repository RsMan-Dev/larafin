use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_db::User;

use crate::commands::{GENERAL_COMMANDS, General, command, known};

/// `POST /sessions/{id}/system/{command}` and `/command/{command}`: a general command without arguments.
pub async fn named(Authenticated(me): Authenticated<User>, Params((session, name)): Params<(String, String)>) -> laravel::Result<NoContent> {
    known(&GENERAL_COMMANDS, &name)?;
    command(&me, &session, "GeneralCommand", General { name, arguments: std::collections::BTreeMap::<String, String>::new() }).await
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct GeneralCommand {
    name: String,
    #[serde(default)]
    arguments: std::collections::BTreeMap<String, String>,
}

/// `POST /sessions/{id}/command`: PascalCase argument keys go out unchanged.
pub async fn general(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Valid(input): Valid<GeneralCommand>) -> laravel::Result<NoContent> {
    known(&GENERAL_COMMANDS, &input.name)?;
    command(&me, &session, "GeneralCommand", General { name: input.name, arguments: input.arguments }).await
}
