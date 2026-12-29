use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the `/Videos/{videoId}/{mediaSourceId}/Attachments` and `/FallbackFont` routes.
pub struct AttachmentsServiceProvider;

impl ServiceProvider for AttachmentsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
