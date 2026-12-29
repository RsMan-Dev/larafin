use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the user data routes: favorites, played state, ratings, and the user data of an item.
pub struct UserDataServiceProvider;

impl ServiceProvider for UserDataServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
