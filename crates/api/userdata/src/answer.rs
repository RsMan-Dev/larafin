use serde::Serialize;


use larafin_db::{Item, User, UserItem};
use larafin_item_resources::{UserDataResource, key_parent};
use larafin_json::Json;
use larafin_sockets::Sockets;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct UserDataChanged {
    user_id: String,
    user_data_list: Vec<UserDataResource>,
}

/// Answers a change, and tells the user's other open clients about it.
pub(crate) fn announce(sockets: &Sockets, user: &User, data: UserDataResource) -> Json<UserDataResource> {
    let list = vec![data.clone()];
    sockets.send_to_user(user.id, "UserDataChanged", UserDataChanged { user_id: user.id.simple().to_string(), user_data_list: list });
    Json(data)
}

pub(crate) async fn changed(user: &User, row: &UserItem, item: &Item) -> laravel::Result<Json<UserDataResource>> {
    let sockets = laravel::resolve::<Sockets>().await?;
    Ok(announce(&sockets, user, UserDataResource::new(Some(row), item, key_parent(item).await?.as_ref())))
}
