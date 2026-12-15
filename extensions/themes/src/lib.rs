//! Themes: each signed-in user's palette on the web client, the admin's default for those who follow it, and the
//! admin's custom stylesheet after it.

mod palette;

use larafin_sdk::{Extension, Request, Response, host};
use palette::{PALETTES, Palette};
use serde::{Deserialize, Serialize};

struct Themes;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Settings {
    default_theme: String,
    custom_css: String,
}

#[derive(Serialize)]
struct Me {
    theme: String,
    follows_admin: bool,
    default: String,
}

#[derive(Deserialize)]
struct Choice {
    theme: String,
}

fn known(id: &str) -> bool {
    PALETTES.iter().any(|p| p.id == id)
}

/// The admin's default, `original` when it names no palette.
fn admin(id: &str) -> &str {
    if known(id) { id } else { "original" }
}

/// The theme a user sees, and whether it is the admin's: their own choice when they made one.
fn effective<'a>(stored: Option<&'a str>, admin_id: &'a str) -> (&'a str, bool) {
    match stored {
        Some(theme) if known(theme) => (theme, false),
        _ => (admin_id, true),
    }
}

/// `None` follows the admin's default (an empty choice or `default`); `Some` names a palette.
fn parse_choice(theme: &str) -> Result<Option<&str>, String> {
    match theme {
        "" | "default" => Ok(None),
        id if known(id) => Ok(Some(id)),
        id => Err(format!("unknown theme `{id}`")),
    }
}

fn key(user: &str) -> String {
    format!("user:{user}")
}

fn state(settings: &Settings, user: &str) -> Me {
    let stored = host::get(&key(user)).and_then(|b| String::from_utf8(b).ok());
    let default = admin(&settings.default_theme);
    let (theme, follows_admin) = effective(stored.as_deref(), default);
    Me { theme: theme.into(), follows_admin, default: default.into() }
}

fn me(settings: &Settings, user: &str) -> Response {
    Response::json(&state(settings, user))
}

/// Everything the page needs at once, the palettes, the user's state and the custom CSS; the browser keeps it 30 seconds.
#[derive(Serialize)]
struct Boot<'a> {
    themes: &'static [Palette],
    me: Me,
    css: &'a str,
}

fn boot(settings: &Settings, user: &str) -> Response {
    let mut response = Response::json(&Boot { themes: PALETTES, me: state(settings, user), css: &settings.custom_css });
    response.headers.push(("cache-control".into(), "private, max-age=30".into()));
    response
}

impl Extension for Themes {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.as_deref() else { return Response::text(401, "sign in first") };
        if (request.method.as_str(), request.path.as_str()) == ("GET", "/themes") {
            return Response::json(&PALETTES);
        }
        let settings = match larafin_sdk::settings::<Settings>() {
            Ok(s) => s,
            Err(e) => return Response::text(500, &e),
        };
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/boot") => boot(&settings, user),
            ("GET", "/me") => me(&settings, user),
            ("POST", "/me") => match request.json::<Choice>().map(|c| parse_choice(&c.theme).map(|t| t.map(str::to_owned))) {
                Ok(Ok(Some(theme))) => {
                    host::set(&key(user), theme.as_bytes());
                    me(&settings, user)
                }
                Ok(Ok(None)) => {
                    host::delete(&key(user));
                    me(&settings, user)
                }
                Ok(Err(e)) | Err(e) => Response::text(400, &e),
            },
            ("GET", "/custom.css") => Response::new(200, "text/css; charset=utf-8", settings.custom_css.into_bytes()),
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(Themes);

#[cfg(test)]
mod tests {
    use super::{effective, parse_choice};

    #[test]
    fn choice_follows_the_admin_unless_made() {
        assert_eq!(effective(None, "midnight"), ("midnight", true));
        assert_eq!(effective(Some("original"), "midnight"), ("original", false));
        assert_eq!(effective(Some("gone"), "midnight"), ("midnight", true));
        assert_eq!(parse_choice(""), Ok(None));
        assert_eq!(parse_choice("default"), Ok(None));
        assert_eq!(parse_choice("oled"), Ok(Some("oled")));
        assert!(parse_choice("nope").is_err());
    }
}
