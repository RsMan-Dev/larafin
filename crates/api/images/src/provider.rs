use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the image routes: items, persons, artists, genres, studios and music genres, the user's avatar and the splash screen.
pub struct ImagesServiceProvider;

impl ServiceProvider for ImagesServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
