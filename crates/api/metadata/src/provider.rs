use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the metadata routes: the remote images and their providers, the download of one, the external ids and TMDb's configuration.
pub struct MetadataServiceProvider;

impl ServiceProvider for MetadataServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
