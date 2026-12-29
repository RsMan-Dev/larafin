//! The channels of the guide: the pages a client lists, one channel, and the id that is not a channel.

use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Channel, User};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_live_tv::{ChannelQuery, ChannelResource, ChannelView, ProgramView, channel_page, one, uuid};
use larafin_names::Paging;
use larafin_openapi::UseApi;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// `GET /live_tv/channels`: the channels a page at a time, in Jellyfin's order.
pub async fn channels(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Query(page): Query<Paging>, Query(q): Query<ChannelQuery>) -> laravel::Result<Scoped<(ProgramView, ChannelView), Page<ChannelResource>>> {
    let user = who.user(me).await?;
    channel_page(&user, page.start_index, page.limit, &q, q.add_current_program, server_id()).await
}

/// `GET /channels/{id}/features` and `/items`: no channel plugin is installed, so no id names a channel; Jellyfin's null channel is an ArgumentException, a 400.
pub async fn not_a_channel(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>) -> laravel::Result<NoContent> {
    who.user(me).await?;
    Err(laravel::abort(400))
}

/// `GET /live_tv/channels/{id}`: a channel, else the library item of that id as Jellyfin's `GetItemById` finds it.
pub async fn channel(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<ChannelResource>>> {
    let user = who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let Some(channel) = Channel::find(uuid(Some(&id))?).await? else {
        return Ok(Response::new(larafin_item_detail::show(Authenticated(user), Query(UserChoice::default()), Params(id), request).await?.into_inner()).into());
    };
    Ok(one(channel, &user, server_id()).await?.into_response().into())
}
