//! The programmes a Live TV response shows: one programme, or the programmes of ids a client asks for.

use laravel::prelude::*;
use laravel::str::Uuid;

use crate::resources::ProgramResource;
use crate::views::ProgramView;
use larafin_db::{AdminPolicy, Channel, Program, User};
use larafin_item_resources::Page;
use larafin_scoped::Scoped;

/// One programme with its channel's name, as `/live_tv/programs/{id}` and `/items/{id}` answer it.
pub async fn one_program(program: Program, me: &User, server_id: &str) -> laravel::Result<Scoped<ProgramView, ProgramResource>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut view = ProgramView::of(server_id, [&program], false).await?;
    view.channel_names = Some(Channel::find(program.channel_id).await?.map(|c| (c.id, c.name)).into_iter().collect());
    Ok(Scoped(view, ProgramResource(program)))
}

/// The programmes of `ids` as `/items?ids=` lists them; none for a user without Live TV.
pub async fn program_page(ids: &[Uuid], me: &User, server_id: &str) -> laravel::Result<Option<Scoped<ProgramView, Page<ProgramResource>>>> {
    if !AdminPolicy::live_tv_access(me) {
        return Ok(None);
    }
    let programs = Program::query().filter(Program::id.is_in(ids)).order_by(Program::start_date).get().await?;
    if programs.is_empty() {
        return Ok(None);
    }
    let total_record_count = programs.len() as u64;
    let view = ProgramView::of(server_id, &programs, true).await?;
    Ok(Some(Scoped(view, Page { items: programs.into_iter().map(ProgramResource).collect(), total_record_count, start_index: 0, owner_id: None })))
}
