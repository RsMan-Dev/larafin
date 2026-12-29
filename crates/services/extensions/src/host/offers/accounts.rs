//! The signed-in user, and the other users' names and roles, as an extension sees them.

use laravel::str::Uuid;
use larafin_db::User;

use crate::bindings::larafin;
use crate::host::state::State;

impl State {
    pub(crate) async fn authenticated_user(&mut self) -> Option<larafin::extension::types::Account> {
        let (id, name, is_admin) = self.caller.me.clone()?;
        Some(larafin::extension::types::Account { id: id.simple().to_string(), name, is_admin })
    }

    pub(crate) async fn user(&mut self, id: String) -> Option<larafin::extension::types::Account> {
        // other users' names and roles: the same permission as `/Users` through `api`
        self.allow("api").ok()?;
        let uuid = Uuid::parse_str(&id).ok()?;
        // the caller is already loaded by authentication: no query for them
        if let Some((me, name, is_admin)) = self.caller.me.clone().filter(|(me, ..)| *me == uuid) {
            return Some(larafin::extension::types::Account { id: me.simple().to_string(), name, is_admin });
        }
        let user = User::find(uuid).await.ok().flatten()?;
        Some(larafin::extension::types::Account { id: uuid.simple().to_string(), name: user.name, is_admin: user.is_admin })
    }

    pub(crate) async fn sign_in(&mut self, user: String) -> Result<(), String> {
        self.allow("auth")?;
        let slot = self.caller.sign_in.as_ref().ok_or("sign-in is only possible while answering a `login` request")?;
        let user = Uuid::parse_str(&user).map_err(|_| format!("`{user}` is not a user id"))?;
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(user);
        Ok(())
    }
}
