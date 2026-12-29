use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the subtitles' routes: uploads, the remote search and the subtitle playlist.
pub struct SubtitlesServiceProvider;

impl ServiceProvider for SubtitlesServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
