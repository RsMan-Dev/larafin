//! Cookies of the web pages that another site shows in a frame, as the webOS app shows ours.

use laravel::auth::{Authenticate, RequestGuard};
use laravel::http::Next;
use crate::prelude::*;

use crate::jellyfin::auth::DeviceTokens;

/// Marks a browser whose pages were first opened in another site's frame.
const MARK: &str = "larafin_framed";

/// Chrome sends no `SameSite=Lax` cookie inside another site's frame, so a sign-in made there is
/// lost at the next page. Jellyfin keeps its token out of cookies; our session is a cookie, so over
/// HTTPS a framed browser gets its cookies as `SameSite=None; Secure` (forgery stays checked by token).
#[laravel::http::middleware]
pub async fn framed_cookies(request: Request, next: Next) -> Response {
    // An extension's call: its own route already went through this.
    if request.extension::<crate::extensions::InProcess>().is_some() {
        return next.run(request).await;
    }
    let framed = request.is_secure()
        && (request.cookie(MARK).is_some()
            || (request.header("sec-fetch-dest") == Some("iframe") && request.header("sec-fetch-site") == Some("cross-site")));
    let legacy = old_webos(request.header("user-agent").unwrap_or_default());
    let mut response = next.run(request).await;
    if legacy {
        rewrite(&mut response, without_same_site, None);
    } else if framed {
        rewrite(&mut response, cross_site, Some(cross_site(&format!("{MARK}=1; Path=/; HttpOnly"))));
    }
    response
}

/// Over HTTP, another site's frame keeps no cookie at all: `SameSite=None` needs `Secure`. There the
/// page sends its Jellyfin token, as Jellyfin's own web client does (header, or `ApiKey` on media
/// URLs), and the token stands for the session. It grants nothing the API did not already.
#[laravel::http::middleware]
pub async fn framed_token(request: Request, next: Next) -> laravel::Result<Response> {
    // shortcut: a valid token is looked up twice (here, then by the guard); only framed pages send one.
    if DeviceTokens.user(&request).await?.is_none() {
        return Ok(next.run(request).await);
    }
    Authenticate::via::<DeviceTokens>().handle(request, next).await
}

/// webOS before 6 runs Chromium < 80, which sends no Sec-Fetch headers but treats a cookie without
/// `SameSite` as `None`, over HTTP too; Chromium 51-66 would reject an explicit `None`.
fn old_webos(agent: &str) -> bool {
    let chrome = agent.split("Chrome/").nth(1).and_then(|v| v.split('.').next()?.parse::<u32>().ok());
    (agent.contains("Web0S") || agent.contains("webOS")) && chrome.is_none_or(|major| major < 80)
}

fn rewrite(response: &mut Response, change: fn(&str) -> String, extra: Option<String>) {
    let headers = response.headers_mut();
    let mut cookies: Vec<String> = headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).map(change).collect();
    cookies.extend(extra);
    headers.remove("set-cookie");
    for cookie in cookies {
        if let Ok(value) = cookie.parse() {
            headers.append("set-cookie", value);
        }
    }
}

fn without_same_site(cookie: &str) -> String {
    cookie.split(';').map(str::trim).filter(|part| !part.to_ascii_lowercase().starts_with("samesite=")).collect::<Vec<_>>().join("; ")
}

fn cross_site(cookie: &str) -> String {
    let kept: Vec<&str> = cookie.split(';').map(str::trim).filter(|part| {
        let part = part.to_ascii_lowercase();
        !part.starts_with("samesite=") && part != "secure"
    }).collect();
    format!("{}; SameSite=None; Secure", kept.join("; "))
}

#[cfg(test)]
mod tests {
    #[test]
    fn cookies_become_cross_site() {
        assert_eq!(super::cross_site("s=1; Path=/; Secure; HttpOnly; SameSite=Lax"), "s=1; Path=/; HttpOnly; SameSite=None; Secure");
    }

    #[test]
    fn old_webos_cookies_lose_same_site() {
        let webos5 = "Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/68.0.3440.106 Safari/537.36 WebAppManager";
        let webos22 = "Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/87.0.4280.88 Safari/537.36 WebAppManager";
        assert!(super::old_webos(webos5));
        assert!(super::old_webos("Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit/538.2 (KHTML, like Gecko) Large Screen WebAppManager Safari/538.2"));
        assert!(!super::old_webos(webos22));
        assert!(!super::old_webos("Mozilla/5.0 (X11; Linux x86_64) Chrome/68.0 Safari/537.36"));
        assert_eq!(super::without_same_site("s=1; Path=/; HttpOnly; SameSite=Lax"), "s=1; Path=/; HttpOnly");
    }
}
