
use larafin_sessions::{Sent, session_state};
use larafin_sockets::Sockets;

use crate::commands::Playstate;

/// Jellyfin's `InactiveSessionThreshold`: a session paused longer than that many minutes is told to stop.
pub async fn stop_inactive() -> laravel::Result<()> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    let minutes = system["InactiveSessionThreshold"].as_i64().unwrap_or(0);
    let open = sockets.sessions();
    if minutes <= 0 || open.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = open.iter().map(|(id, _)| *id).collect();
    let (_, _, _, playing) = session_state(&ids).await?;
    let now = laravel::now().timestamp().as_second();
    for ((session, user), playing) in open.into_iter().zip(playing) {
        if let Some(p) = playing.filter(|p| p.paused_at.is_some_and(|at| now - at > minutes * 60)) {
            let args = Playstate { command: "Stop".into(), seek_position_ticks: p.state.position_ticks };
            sockets.send(session, "Playstate", Sent { args, controlling_user_id: user.simple().to_string() });
        }
    }
    Ok(())
}
