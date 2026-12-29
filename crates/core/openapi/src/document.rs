//! An OpenAPI 3.1 description, built with [`aide`], of the routes whose handlers are wrapped in [`api`].
//! Each extractor says what it reads with [`Input`], each return type what it answers with [`Output`].
//! The tag of an operation is its handler's module, in PascalCase, and its id is `Tag_handler`.
//!
//! ```ignore
//! route.get("/users/{id}", api(users::show));
//! ```

use std::any::type_name;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{LazyLock, Mutex};

use aide::generate::{GenContext, in_context};
use aide::openapi::{Components, Info, OpenApi, Operation, PathItem, Paths, ReferenceOr, Response, SchemaObject, StatusCode};
use aide::operation::{ParamLocation, parameters_from_schema};
use laravel::routing::RouteTable;
use schemars::{JsonSchema, Schema};



/// The extension a `Params<T>` leaves its schema in, until the URI's parameter names are known.
pub(crate) const PARAMS: &str = "x-laravel-params";

/// Builds the description of one handler's operation.
type Describer = fn(&mut GenContext) -> Operation;

/// How a handler is described, and the API module that names it when its own path does not.
type Described = (Describer, Option<&'static str>);

/// The handlers wrapped by [`api`], by type name, as `route.handler` spells them.
static DESCRIBERS: LazyLock<Mutex<HashMap<&'static str, Described>>> = LazyLock::new(Default::default);

/// What an extractor reads from a request.
pub trait Input {
    fn operation_input(_ctx: &mut GenContext, _operation: &mut Operation) {}

    fn inferred_early_responses(_ctx: &mut GenContext, _operation: &mut Operation) -> Vec<(Option<StatusCode>, Response)> {
        Vec::new()
    }
}

/// What a handler answers with.
pub trait Output {
    fn operation_response(_ctx: &mut GenContext, _operation: &mut Operation) -> Option<Response> {
        None
    }

    fn inferred_responses(_ctx: &mut GenContext, _operation: &mut Operation) -> Vec<(Option<StatusCode>, Response)> {
        Vec::new()
    }
}

/// A handler taking the extractors `Args` and answering with `O`: the operation it describes.
pub trait Describe<Args> {
    fn describe(ctx: &mut GenContext) -> Operation;
}

macro_rules! describe {
    ($($input:ident),*) => {
        impl<F, Fut, O, $($input),*> Describe<($($input,)*)> for F
        where
            F: FnOnce($($input),*) -> Fut,
            Fut: Future<Output = O>,
            O: Output,
            $($input: Input,)*
        {
            #[allow(unused_mut)]
            fn describe(ctx: &mut GenContext) -> Operation {
                let mut operation = Operation::default();
                $($input::operation_input(ctx, &mut operation);)*
                let mut inferred = O::inferred_responses(ctx, &mut operation);
                $(inferred.extend($input::inferred_early_responses(ctx, &mut operation));)*
                let responses = operation.responses.get_or_insert_default();
                for (status, response) in inferred {
                    match status {
                        Some(status) => responses.responses.entry(status).or_insert(ReferenceOr::Item(response)),
                        None => responses.default.get_or_insert(ReferenceOr::Item(response)),
                    };
                }
                operation
            }
        }
    };
}

describe!();
describe!(A1);
describe!(A1, A2);
describe!(A1, A2, A3);
describe!(A1, A2, A3, A4);
describe!(A1, A2, A3, A4, A5);
describe!(A1, A2, A3, A4, A5, A6);
describe!(A1, A2, A3, A4, A5, A6, A7);
describe!(A1, A2, A3, A4, A5, A6, A7, A8);

/// Records how `handler` is described, and returns it unchanged so laravel routes it as before.
pub fn api<F: Describe<Args> + 'static, Args>(handler: F) -> F {
    record(handler, None)
}

/// [`api`] for a handler that lives outside the crate of its API module: `tag` is the module's.
pub fn api_of<F: Describe<Args> + 'static, Args>(tag: &'static str, handler: F) -> F {
    record(handler, Some(tag))
}

fn record<F: Describe<Args> + 'static, Args>(handler: F, tag: Option<&'static str>) -> F {
    let describer: Describer = <F as Describe<Args>>::describe;
    DESCRIBERS.lock().expect("openapi describers").insert(type_name::<F>(), (describer, tag));
    handler
}

/// The OpenAPI document of the routes described by [`api`], as `app` names them.
pub fn spec(app: &laravel::Application, version: String) -> OpenApi {
    let info = Info { title: app.config().app.name.clone(), version, ..Default::default() };
    document(app.routes(), info)
}

/// The OpenAPI document of every route described by [`api`].
pub(crate) fn document(routes: &RouteTable, info: Info) -> OpenApi {
    in_context(|ctx| {
        let mut paths = Paths::default();
        let mut ids = HashSet::new();
        let mut firsts: HashMap<String, String> = HashMap::new();
        for route in routes.iter() {
            let Some((describe, module)) = DESCRIBERS.lock().expect("openapi describers").get(route.handler.as_str()).copied() else { continue };
            let base = describe(ctx);
            let (tag, id) = names(&route.handler);
            let tag = module.map_or(tag, str::to_owned);
            for (path, names, suffix) in variants(&route.uri) {
                for method in &route.methods {
                    let mut operation = base.clone();
                    operation.tags = vec![tag.clone()];
                    let first = firsts.entry(format!("{tag}_{id}{suffix}")).or_insert_with(|| path.clone());
                    let mut name = format!("{tag}_{id}{suffix}{}", distinct(&path, first));
                    if ids.contains(&name) {
                        name.push_str(&case(&method.to_lowercase(), true));
                    }
                    parameters(ctx, &mut operation, &names, method == "GET");
                    let item = paths.paths.entry(path.clone()).or_insert_with(|| ReferenceOr::Item(PathItem::default()));
                    let ReferenceOr::Item(item) = item else { continue };
                    if let Some(slot) = slot(item, method) {
                        operation.operation_id = Some(unique(&mut ids, name));
                        *slot = Some(operation);
                    }
                }
            }
        }
        let schemas = ctx.schema.take_definitions(true).into_iter().filter_map(|(name, value)| {
            let json_schema = Schema::try_from(value).ok()?;
            Some((name, SchemaObject { json_schema, example: None, external_docs: None }))
        });
        let components = Components { schemas: schemas.collect(), ..Default::default() };
        OpenApi { info, paths: Some(paths), components: Some(components), ..Default::default() }
    })
}

/// The operation of `method` in a path item; `HEAD`, which a `GET` route also answers, has none.
fn slot<'a>(item: &'a mut PathItem, method: &str) -> Option<&'a mut Option<Operation>> {
    Some(match method {
        "GET" => &mut item.get,
        "POST" => &mut item.post,
        "PUT" => &mut item.put,
        "PATCH" => &mut item.patch,
        "DELETE" => &mut item.delete,
        "OPTIONS" => &mut item.options,
        "TRACE" => &mut item.trace,
        _ => return None,
    })
}

/// Puts the URI's parameters first, typed by the `Params<T>` schema by name or by position, and
/// moves the JSON body of a `GET` to its query string.
fn parameters(ctx: &mut GenContext, operation: &mut Operation, names: &[String], get: bool) {
    let schema = operation.extensions.shift_remove(PARAMS);
    let mut properties = serde_json::Map::new();
    for (index, name) in names.iter().enumerate() {
        let property = schema.as_ref().and_then(|schema| {
            let property = schema.get("properties").and_then(|properties| properties.get(name));
            let item = schema.get("prefixItems").and_then(|items| items.get(index));
            let single = (names.len() == 1 && property.is_none() && item.is_none()).then_some(schema);
            property.or(item).or(single).cloned()
        });
        properties.insert(name.clone(), property.unwrap_or_else(|| String::json_schema(&mut ctx.schema).to_value()));
    }
    let path = schemars::json_schema!({ "type": "object", "properties": properties, "required": names });
    let path = parameters_from_schema(ctx, path, ParamLocation::Path).into_iter().map(ReferenceOr::Item);
    operation.parameters.splice(0..0, path);
    if !get {
        return;
    }
    let Some(ReferenceOr::Item(mut body)) = operation.request_body.take() else { return };
    let Some(schema) = body.content.shift_remove("application/json").and_then(|media| media.schema) else { return };
    let query = parameters_from_schema(ctx, schema.json_schema, ParamLocation::Query);
    operation.parameters.extend(query.into_iter().map(ReferenceOr::Item));
}

/// The tag and operation id of a handler, from its path: `larafin_api_live_tv::guide::get_channels` gives `LiveTv` and
/// `getChannels`. A crate of the API names its module, whichever file the handler is in; elsewhere the parent module does.
fn names(handler: &str) -> (String, String) {
    let mut segments = handler.rsplit("::").filter(|segment| !segment.starts_with('{'));
    let id = segments.next().unwrap_or(handler);
    let tag = handler.split("::").next().and_then(|name| name.strip_prefix("larafin_api_")).or(segments.next()).unwrap_or("default");
    (case(tag, true), case(id, false))
}

fn case(name: &str, upper: bool) -> String {
    let mut out = String::new();
    for (index, word) in name.split('_').filter(|word| !word.is_empty()).enumerate() {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            if upper || index > 0 { out.extend(first.to_uppercase()) } else { out.push(first) }
            out.extend(chars);
        }
    }
    out
}

/// What tells `path` apart from `first`, the path its handler was first mounted on: its other
/// segments in PascalCase, a parameter as `By<Name>`. `/users/{user_id}/items` against `/items`
/// gives `UsersByUserId`.
fn distinct(path: &str, first: &str) -> String {
    let known: HashSet<&str> = first.split('/').collect();
    let segment = |segment: &str| match segment.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')) {
        Some(name) => format!("By{}", case(name, true)),
        None => case(&segment.replace(['-', '.'], "_"), true),
    };
    path.split('/').filter(|part| !part.is_empty() && !known.contains(part)).map(segment).collect()
}

fn unique(ids: &mut HashSet<String>, id: String) -> String {
    let mut candidate = id.clone();
    let mut count = 1;
    while !ids.insert(candidate.clone()) {
        count += 1;
        candidate = format!("{id}{count}");
    }
    candidate
}

/// The OpenAPI paths of a URI, its parameter names, and the operation id suffix of each: an
/// optional `{index?}` gives the path without it, then the path with it and the suffix `ByIndex`.
fn variants(uri: &str) -> Vec<(String, Vec<String>, String)> {
    let mut variants = vec![(String::new(), Vec::new(), String::new())];
    for segment in uri.split('/').filter(|segment| !segment.is_empty()) {
        let name = segment.strip_prefix('{').and_then(|rest| rest.strip_suffix('}'));
        let optional = name.and_then(|name| name.strip_suffix('?'));
        if let Some(name) = optional {
            let with: Vec<_> = variants
                .iter()
                .map(|(path, names, suffix)| {
                    let names = names.iter().cloned().chain([name.to_owned()]).collect();
                    (format!("{path}/{{{name}}}"), names, format!("{suffix}By{}", case(name, true)))
                })
                .collect();
            variants.extend(with);
            continue;
        }
        for (path, names, _) in &mut variants {
            match name {
                Some(name) => {
                    let name = name.trim_start_matches('*');
                    names.push(name.to_owned());
                    path.push_str(&format!("/{{{name}}}"));
                }
                None => {
                    let inner = segment.split('{').skip(1).filter_map(|part| part.split_once('}'));
                    names.extend(inner.map(|(name, _)| name.to_owned()));
                    path.push_str(&format!("/{segment}"));
                }
            }
        }
    }
    for (path, _, _) in &mut variants {
        if path.is_empty() {
            path.push('/');
        }
    }
    variants
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::any::type_name_of_val;

    #[test]
    fn names_come_from_the_handler_path() {
        assert_eq!(names("app::api::live_tv::get_channels"), ("LiveTv".into(), "getChannels".into()));
        assert_eq!(names("larafin_api_live_tv::guide::get_channels"), ("LiveTv".into(), "getChannels".into()));
        assert_eq!(names("app::users::show::{{closure}}"), ("Users".into(), "show".into()));
    }

    #[test]
    fn optional_parameters_give_two_paths() {
        let paths: Vec<_> = variants("/items/{id}/images/{kind}/{index?}").into_iter().map(|(p, n, s)| (p, n.len(), s)).collect();
        assert_eq!(paths, [
            ("/items/{id}/images/{kind}".into(), 2, String::new()),
            ("/items/{id}/images/{kind}/{index}".into(), 3, "ByIndex".into()),
        ]);
        assert_eq!(variants("/files/{*path}")[0].0, "/files/{path}");
        assert_eq!(variants("/videos/{id}/stream.{container}")[0].1, ["id", "container"]);
    }

    #[test]
    fn a_handler_mounted_twice_is_named_by_its_other_segments() {
        assert_eq!(distinct("/users/{user_id}/items", "/items"), "UsersByUserId");
        assert_eq!(distinct("/movies/{id}/similar", "/items/{id}/similar"), "Movies");
        assert_eq!(distinct("/items", "/items"), "");
    }

    #[test]
    fn ids_are_unique() {
        let mut ids = HashSet::new();
        assert_eq!(unique(&mut ids, "show".into()), "show");
        assert_eq!(unique(&mut ids, "show".into()), "show2");
    }

    #[test]
    fn a_handler_is_described_only_once_it_is_wrapped_by_api() {
        async fn handler() -> &'static str {
            "x"
        }
        assert!(!DESCRIBERS.lock().unwrap().contains_key(type_name_of_val(&handler)));
        let _wrapped = api(handler);
        assert!(DESCRIBERS.lock().unwrap().contains_key(type_name_of_val(&handler)));
    }

    #[test]
    fn a_document_of_no_routes_has_no_paths() {
        let document = document(&RouteTable::default(), Info::default());
        assert!(document.paths.unwrap().paths.is_empty());
    }
}
