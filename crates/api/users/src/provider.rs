use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::routes;

/// Registers the user routes: sign-in, the login screen's list, the profile and the administrators' management.
pub struct UsersServiceProvider;

impl ServiceProvider for UsersServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.routing().api(routes::routes);
    }
}
