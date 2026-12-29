use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the playback routes: the file, the HLS playlists and segments, the subtitles and the session reports.
pub struct PlaybackServiceProvider;

impl ServiceProvider for PlaybackServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
