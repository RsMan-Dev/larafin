//! Cinema mode: before a movie, trailers of unwatched movies and a random pre-roll; the administrators' settings.

mod jellyfin;
mod lineup;
mod plan;
mod settings;

use larafin_sdk::{Extension, Request, Response};
use settings::Settings;

struct CinemaMode;

impl Extension for CinemaMode {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        match jellyfin::is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(500, &e),
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/settings") => Response::json(&Settings::load()),
            ("PUT", "/settings") => match request.json::<Settings>().and_then(|settings| settings.check().map(|()| settings)) {
                Ok(settings) => {
                    settings.save();
                    Response::text(204, "")
                }
                Err(e) => Response::text(400, &e),
            },
            _ => Response::text(404, "not found"),
        }
    }

    fn intros(item: String, user: String) -> Result<Vec<String>, String> {
        lineup::lineup(&item, &user)
    }
}

larafin_sdk::export!(CinemaMode);
