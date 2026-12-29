use super::owner::Owner;
use super::state::Jobs;
use crate::live::Runs;

/// `DELETE /Videos/ActiveEncodings`, and a playback stopped: ends the runs of `owner`.
pub async fn stop(owner: &Owner) -> laravel::Result<()> {
    laravel::resolve::<Runs>().await?.stop(owner);
    laravel::resolve::<Jobs>().await?.stop_commands(owner).await;
    Ok(())
}
