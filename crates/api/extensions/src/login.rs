use std::sync::{Arc, Mutex};

use laravel::auth::Auth;
use laravel::prelude::*;

use larafin_db::User;
use larafin_extensions::{Caller, HostRequest};

use crate::call::answered;

/// `GET /web/login/{id}/{*path}`: an extension's sign-in pages (hook `login`), open to anyone; the account its
/// `sign-in` chose is signed in once it has answered, unless larafin refuses that account.
pub async fn login(auth: Auth<User>, Params((id, path)): Params<(String, String)>, request: Request) -> laravel::Result<Response> {
    let extension = larafin_extensions::get(&id).filter(|e| e.has("login")).ok_or_else(|| laravel::abort(404))?;
    let chosen = Arc::new(Mutex::new(None));
    let ip = request.ip();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let mut headers: Vec<(String, String)> = request.headers().iter().filter(|(n, _)| *n != "authorization" && *n != "cookie").filter_map(|(n, v)| Some((n.to_string(), v.to_str().ok()?.to_owned()))).collect();
    // only its own cookies (`<id>_...`), never larafin's session
    let own = format!("{id}_");
    let cookies: Vec<&str> = request.headers().get_all("cookie").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).map(str::trim).filter(|c| c.starts_with(&own)).collect();
    if !cookies.is_empty() {
        headers.push(("cookie".into(), cookies.join("; ")));
    }
    let sent = HostRequest { method: "GET".into(), path: format!("/{path}"), query, headers, body: Vec::new(), user: None };
    let answer = larafin_extensions::handle(extension, Caller { sign_in: Some(chosen.clone()), ip: Some(ip), ..Caller::default() }, sent).await;
    let chosen = *chosen.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = chosen {
        let user = User::find(id).await?.ok_or_else(|| laravel::abort(403))?;
        if larafin_accounts::refusal(&user, request.ip()).await?.is_some() {
            return Err(laravel::abort(403));
        }
        auth.login(&user).await?;
    }
    Ok(answered(answer))
}
