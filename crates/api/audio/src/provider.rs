use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the audio routes: the stream, the universal stream and the HLS segments.
pub struct AudioServiceProvider;

impl ServiceProvider for AudioServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
