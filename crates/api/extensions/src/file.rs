use laravel::prelude::*;

/// `GET /extensions/{id}/{stamp}/{file}`: `client.js` and the modules it imports, `style.css` or a `lang.<language>.yml`,
/// cached for good since the path carries the version: a module's relative imports carry it too.
pub async fn file(Params((id, _stamp, file)): Params<(String, String, String)>) -> laravel::Result<Response> {
    let content_type = match file.as_str() {
        f if larafin_extensions::is_module(f) => "text/javascript; charset=utf-8",
        "style.css" => "text/css; charset=utf-8",
        f if larafin_extensions::lang_of(f).is_some() => "text/yaml; charset=utf-8",
        _ => return Err(laravel::abort(404)),
    };
    let extension = larafin_extensions::get(&id).filter(|e| e.enabled || larafin_extensions::lang_of(&file).is_some()).ok_or_else(|| laravel::abort(404))?;
    let bytes = tokio::fs::read(extension.dir.join(&file)).await.map_err(|_| laravel::abort(404))?;
    Ok(laravel::axum::body::Bytes::from(bytes).with_header("content-type", content_type).with_header("cache-control", "public, max-age=31536000, immutable").into_response())
}
