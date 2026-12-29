use laravel::prelude::*;
use serde::Serialize;

use larafin_configuration::NameValuePair;
use larafin_db::{Library, User};
use larafin_json::Json;
use larafin_localization::{Country, Culture, ParentalRating};

use crate::content_type::{ancestors, containing_folder, content_type_options, stored_types};
use crate::update::editable;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct EditorOptions {
    parental_rating_options: &'static Vec<ParentalRating>,
    countries: &'static Vec<Country>,
    cultures: &'static Vec<Culture>,
    external_id_infos: Vec<larafin_metadata::ExternalIdInfo>,
    content_type: Option<String>,
    content_type_options: Vec<NameValuePair>,
}

/// `GET /items/{id}/metadata_editor`
pub async fn editor(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<EditorOptions>> {
    let item = editable(&user, &id).await?;
    let (parental_rating_options, countries, cultures) = larafin_accounts::lists().await?;
    // As Jellyfin: the type of the item's folder, and the options, when nothing is inherited or the folder has its own type.
    let stored = stored_types().await?;
    let folder = containing_folder(&item);
    let configured = folder.as_ref().and_then(|f| stored.0.get(f).cloned().flatten());
    let inherited = match item.library_id {
        Some(library) => Library::find(library).await?.map(|l| l.kind).filter(|k| k != "mixed"),
        None => None,
    }.or_else(|| folder.as_deref().and_then(|f| ancestors(f).filter_map(|p| stored.0.get(p).cloned().flatten()).last()));
    let offered = inherited.is_none() || configured.is_some();
    Ok(Json(EditorOptions { parental_rating_options, countries, cultures, external_id_infos: larafin_metadata::infos(&item.kind),
        content_type: configured.filter(|_| offered), content_type_options: if offered { content_type_options(inherited.as_deref()) } else { Vec::new() } }))
}
