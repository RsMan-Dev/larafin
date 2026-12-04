//! Cookies of the web pages that another site shows in a frame, as the webOS app shows ours.

use laravel::http::Next;
use laravel::prelude::*;

/// Marks a browser whose pages were first opened in another site's frame.
const MARK: &str = "larafin_framed";

/// Chrome sends no `SameSite=Lax` cookie inside another site's frame, so a sign-in made there is
/// lost at the next page. Jellyfin keeps its token out of cookies; our session is a cookie, so over
/// HTTPS a framed browser gets its cookies as `SameSite=None; Secure` (forgery stays checked by token).
#[laravel::http::middleware]
pub async fn framed_cookies(request: Request, next: Next) -> Response {
    let framed = request.is_secure()
        && (request.cookie(MARK).is_some()
            || (request.header("sec-fetch-dest") == Some("iframe") && request.header("sec-fetch-site") == Some("cross-site")));
    let mut response = next.run(request).await;
    if framed {
        let headers = response.headers_mut();
        let mut cookies: Vec<String> = headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).map(cross_site).collect();
        cookies.push(cross_site(&format!("{MARK}=1; Path=/; HttpOnly")));
        headers.remove("set-cookie");
        for cookie in cookies {
            if let Ok(value) = cookie.parse() {
                headers.append("set-cookie", value);
            }
        }
    }
    response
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
}
