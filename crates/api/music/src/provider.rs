use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the music routes: the instant mixes and the lyrics of a track.
pub struct MusicServiceProvider;

impl ServiceProvider for MusicServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
