//! The `auth` hook: an extension that checks a password against its own directory decides a sign-in larafin's own accounts do not.

use std::time::Duration;

use super::{failed, within};
use crate::host::Caller;

/// On the path of a sign-in: a directory server answers over the network.
pub(crate) const AUTH_BUDGET: Duration = Duration::from_secs(10);

/// `auth`: the first extension with an answer decides; one that fails or runs late leaves it to the next, then to larafin.
pub async fn check_password(name: &str, password: &str) -> Option<bool> {
    for extension in crate::extensions::with_hook("auth") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(AUTH_BUDGET)).await?;
            hooks.call_check_password(name, password).await
        };
        match within(AUTH_BUDGET, answer).await {
            Ok(Ok(Some(decided))) => return Some(decided),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed(&extension, "auth", error),
            Err(error) => failed(&extension, "auth", format!("{error:#}")),
        }
    }
    None
}
