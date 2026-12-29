use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the metadata's services when the application boots: the MusicBrainz pace every refresh shares.
pub struct MetadataServiceProvider;

impl ServiceProvider for MetadataServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
