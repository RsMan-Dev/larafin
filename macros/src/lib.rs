//! `#[extend_serialize]` on a model and `#[serialize_extension]` on its resource's `impl` block: the resource wraps the model,
//! and it serializes as the model's columns, then the accessors marked `#[append]`, as Laravel's `$appends` and a
//! `JsonResource`'s `when`.
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{ToTokens, quote};
use syn::parse::{Parse, ParseStream};
use syn::visit_mut::{self, VisitMut};
use syn::{Ident, ImplItem, ItemImpl, ItemStruct, Lifetime, LitStr, Meta, Path, ReturnType, Token, Type, TypeReference, parse_macro_input, parse_quote};

/// `#[extend_serialize]` above `#[model]`: the model's derived `Serialize` (and `Deserialize`, when it derives it) become
/// the functions `Model::serialize` and `Model::deserialize`, which its resource serializes through. The model itself
/// implements no `Serialize` trait: a response serializes its resource, so the compiler finds every place that would not.
/// Reading the model back ignores the keys the resource added.
#[proc_macro_attribute]
pub fn extend_serialize(_: TokenStream, item: TokenStream) -> TokenStream {
    let mut model = parse_macro_input!(item as ItemStruct);
    let columns = columns(&mut model);
    let name = &model.ident;
    let remote = name.to_string();
    model.attrs.push(parse_quote!(#[serde(remote = #remote)]));
    let derives_deserialize = model.attrs.iter().filter(|a| a.path().is_ident("derive")).any(|a| {
        a.parse_args_with(syn::punctuated::Punctuated::<Path, Token![,]>::parse_terminated)
            .is_ok_and(|paths| paths.iter().any(|p| p.segments.last().is_some_and(|s| s.ident == "Deserialize")))
    });
    let deserialize = derives_deserialize.then(|| {
        quote! {
            impl<'de> ::serde::Deserialize<'de> for #name {
                fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> ::core::result::Result<Self, D::Error> {
                    #name::deserialize(deserializer)
                }
            }
        }
    });
    quote!(#model #deserialize #columns).into()
}

/// `ModelColumns`: the model's fields with their serde and schemars attributes, for the schema of what
/// `Model::serialize` writes, read through `Model::columns_schema`. Dates are written as strings and
/// `db::Json<T>` as its `T`. The model derives no schema itself: its resource's `#[serialize_extension]` gives it.
fn columns(model: &mut ItemStruct) -> Tokens {
    let mut shadow = model.clone();
    shadow.ident = quote::format_ident!("{}Columns", model.ident);
    shadow.vis = parse_quote!(pub);
    shadow.attrs.retain(|attr| attr.path().is_ident("serde") || attr.path().is_ident("doc"));
    let defaults = shadow.attrs.iter().any(|attr| attr.path().is_ident("serde") && attr.meta.to_token_stream().to_string().contains("default"));
    for field in &mut shadow.fields {
        field.attrs.retain(|attr| ["serde", "schemars", "doc"].iter().any(|name| attr.path().is_ident(name)));
        AsWritten.visit_type_mut(&mut field.ty);
    }
    model.attrs.retain(|attr| !attr.path().is_ident("schemars"));
    for attr in &mut model.attrs {
        if !attr.path().is_ident("derive") {
            continue;
        }
        if let Ok(paths) = attr.parse_args_with(syn::punctuated::Punctuated::<Path, Token![,]>::parse_terminated) {
            let kept = paths.into_iter().filter(|p| p.segments.last().is_none_or(|s| s.ident != "JsonSchema"));
            *attr = parse_quote!(#[derive(#(#kept),*)]);
        }
    }
    for field in &mut model.fields {
        field.attrs.retain(|attr| !attr.path().is_ident("schemars"));
    }
    let default = defaults.then(|| quote!(#[derive(Default)]));
    let (name, shadow_name) = (&model.ident, &shadow.ident);
    quote! {
        #[derive(::schemars::JsonSchema)]
        #default
        #[allow(dead_code)]
        #shadow

        impl #name {
            #[doc(hidden)]
            pub fn columns_schema(generator: &mut ::schemars::SchemaGenerator) -> ::schemars::Schema {
                <#shadow_name as ::schemars::JsonSchema>::json_schema(generator)
            }
        }
    }
}

/// A column's type as its JSON is written: a date as a string, `db::Json<T>` as `T`.
// shortcut: laravel's column types don't derive JsonSchema yet; drop this visitor once they do.
struct AsWritten;

impl VisitMut for AsWritten {
    fn visit_type_mut(&mut self, ty: &mut Type) {
        if let Type::Path(path) = ty
            && let Some(last) = path.path.segments.last()
        {
            if ["Timestamp", "Date", "DateTime", "Zoned", "Time"].iter().any(|name| last.ident == name) {
                *ty = parse_quote!(::std::string::String);
            } else if last.ident == "Json"
                && let syn::PathArguments::AngleBracketed(args) = &last.arguments
                && let Some(syn::GenericArgument::Type(inner)) = args.args.first()
            {
                *ty = inner.clone();
            }
        }
        visit_mut::visit_type_mut(self, ty);
    }
}

/// `#[serialize_extension(view = ItemView, model = Item, rename_all = "PascalCase", clone)]` on `impl ItemResource`, where
/// `ItemResource` is the resource a response serializes in place of the model `Item`.
///
/// Generates the resource itself, `pub struct ItemResource(pub Item)`, with `Deref<Target = Item>`, `From<Item>` and, with
/// `clone`, `Clone`: the macro cannot see whether the model derives `Clone`, so the resource asks for it. It generates
/// `ItemJson<'json>` (the model's columns, then one field per accessor; `when` shows it only if the view's
/// `visible("Key")`, `Option`s are omitted when `None`), `ItemJson::new(&resource, &view)`, the resource's `Serialize` and
/// `JsonSchema` through it, and `view.scope(|| ...)`, which gives that `Serialize` the view (else the view's `Default`).
/// The schema is named after the model. The columns are written through `Model::serialize`, which `#[extend_serialize]`
/// gives the model, so the model is referred to by the `model` path, as the caller has it in scope.
///
/// The generated code names `Scope`, the trait `view` implements, so the caller imports it beside the view. A
/// `transform` expression and a `#[append(extends)]` accessor's `extends` are written by the caller too, and so are
/// the `extends` function's import.
///
/// An accessor takes `&self` (through the resource's `Deref`, the model's fields and methods), or `&self` and the view; the
/// methods left unmarked are untouched. `#[append]`, `#[append(when)]`, `#[append(when = "Key", rename = "Key")]`,
/// `#[append(flatten)]`, `#[append(extends)]` (a flattened base its schema extends, see `base_item::extends`) or
/// `#[append(null)]` (a `None` written as `null`) mark the accessors that are written.
#[proc_macro_attribute]
pub fn serialize_extension(args: TokenStream, item: TokenStream) -> TokenStream {
    let options = parse_macro_input!(args as Options);
    let block = parse_macro_input!(item as ItemImpl);
    expand(options, block).unwrap_or_else(syn::Error::into_compile_error).into()
}

struct Options {
    view: Path,
    model: Path,
    rename_all: Option<LitStr>,
    /// `schema = "Name"` on a `#[laravel::input]` model, whose derive already gives its schema: the answer is described under that name.
    schema: Option<LitStr>,
    /// `transform = expr`: a `schemars::transform::Transform` run on the generated schema.
    transform: Option<syn::Expr>,
    /// `clone`: the model is `Clone`, so the resource is too.
    clone: bool,
}

impl Parse for Options {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let (mut view, mut model, mut rename_all, mut schema, mut transform, mut clone) = (None, None, None, None, None, false);
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            if key == "clone" {
                clone = true;
            } else {
                input.parse::<Token![=]>()?;
                match key.to_string().as_str() {
                    "view" => view = Some(input.parse()?),
                    "model" => model = Some(input.parse()?),
                    "rename_all" => rename_all = Some(input.parse()?),
                    "schema" => schema = Some(input.parse()?),
                    "transform" => transform = Some(input.parse()?),
                    _ => return Err(syn::Error::new(key.span(), "expected `view`, `model`, `rename_all`, `schema`, `transform` or `clone`")),
                }
            }
            if input.parse::<Option<Token![,]>>()?.is_none() {
                break;
            }
        }
        let view = view.ok_or_else(|| input.error("expected `view = ViewType`"))?;
        let model = model.ok_or_else(|| input.error("expected `model = ModelType`"))?;
        Ok(Options { view, model, rename_all, schema, transform, clone })
    }
}

/// Gives the borrows an accessor returns the resource's lifetime.
struct Borrowed;

impl VisitMut for Borrowed {
    fn visit_type_reference_mut(&mut self, reference: &mut TypeReference) {
        reference.lifetime.get_or_insert_with(|| parse_quote!('json));
        visit_mut::visit_type_reference_mut(self, reference);
    }

    fn visit_lifetime_mut(&mut self, lifetime: &mut Lifetime) {
        if lifetime.ident == "_" {
            *lifetime = parse_quote!('json);
        }
    }
}

/// A snake_case name cased as serde's `rename_all` rule.
fn cased(name: &str, rule: Option<&str>) -> String {
    let pascal = || name.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>();
    match rule {
        Some("PascalCase") => pascal(),
        Some("camelCase") => name[..1].to_owned() + &pascal()[1..],
        _ => name.to_owned(),
    }
}

fn is_option(ty: &Type) -> bool {
    matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Option"))
}

fn expand(options: Options, mut block: ItemImpl) -> syn::Result<Tokens> {
    let rule = options.rename_all.as_ref().map(LitStr::value);
    let (mut fields, mut inits) = (Vec::new(), Vec::new());
    for item in &mut block.items {
        let ImplItem::Fn(method) = item else { continue };
        let Some(at) = method.attrs.iter().position(|a| a.path().is_ident("append")) else { continue };
        let attr = method.attrs.remove(at);
        let (mut when, mut rename, mut flatten, mut extends, mut null) = (None, None, false, false, false);
        if matches!(attr.meta, Meta::List(_)) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("when") {
                    when = Some(if meta.input.peek(Token![=]) { Some(meta.value()?.parse::<LitStr>()?.value()) } else { None });
                } else if meta.path.is_ident("rename") {
                    rename = Some(meta.value()?.parse::<LitStr>()?.value());
                } else if meta.path.is_ident("flatten") {
                    flatten = true;
                } else if meta.path.is_ident("extends") {
                    extends = true;
                } else if meta.path.is_ident("null") {
                    null = true;
                } else {
                    return Err(meta.error("expected `when`, `rename`, `flatten`, `extends` or `null`"));
                }
                Ok(())
            })?;
        }
        let name = method.sig.ident.clone();
        let call = if method.sig.inputs.len() > 1 { quote!(resource.#name(view)) } else { quote!(resource.#name()) };
        let mut ty: Type = match &method.sig.output {
            ReturnType::Default => parse_quote!(()),
            ReturnType::Type(_, ty) => (**ty).clone(),
        };
        Borrowed.visit_type_mut(&mut ty);
        let key = rename.clone().unwrap_or_else(|| cased(&name.to_string(), rule.as_deref()));
        let when = when.map(|when| when.unwrap_or_else(|| key.clone()));
        let (ty, value) = match when {
            Some(when) if is_option(&ty) => (ty, quote!(show(#when).then(|| #call).flatten())),
            Some(when) => (parse_quote!(::core::option::Option<#ty>), quote!(show(#when).then(|| #call))),
            None => (ty, call),
        };
        let mut attrs = Vec::new();
        if extends {
            let schema = format!("extends::<{}>", quote!(#ty)).replace(' ', "");
            attrs.push(quote!(#[serde(flatten)] #[schemars(schema_with = #schema)]));
        } else if flatten {
            attrs.push(quote!(#[serde(flatten)]));
        } else if is_option(&ty) && !null {
            attrs.push(quote!(#[serde(skip_serializing_if = "Option::is_none")]));
        }
        if let Some(rename) = rename {
            attrs.push(quote!(#[serde(rename = #rename)]));
        }
        fields.push(quote!(#(#attrs)* #name: #ty));
        inits.push(quote!(#name: #value));
    }
    let (view, model) = (&options.view, &options.model);
    let resource = &*block.self_ty;
    let Type::Path(_) = resource else { return Err(syn::Error::new_spanned(resource, "expected a resource's name")) };
    let name = &model.segments.last().ok_or_else(|| syn::Error::new_spanned(model, "expected a model's name"))?.ident;
    let model_path = quote!(#model).to_string().replace(' ', "");
    let json = quote::format_ident!("{name}Json");
    let columns = format!("{model_path}::serialize");
    let schema_impl = options.schema.is_none().then(|| {
        quote! {
            impl ::schemars::JsonSchema for #resource {
                fn schema_name() -> ::std::borrow::Cow<'static, str> {
                    <#json<'static> as ::schemars::JsonSchema>::schema_name()
                }

                fn json_schema(generator: &mut ::schemars::SchemaGenerator) -> ::schemars::Schema {
                    <#json<'static> as ::schemars::JsonSchema>::json_schema(generator)
                }
            }
        }
    });
    let (schema, shadow) = (options.schema.as_ref().map_or_else(|| name.to_string(), LitStr::value), format!("{model_path}::columns_schema"));
    let rename_all = options.rename_all.map(|rule| quote!(#[serde(rename_all = #rule)]));
    let transform = options.transform.map(|t| quote!(#[schemars(transform = #t)]));
    let clone = options.clone.then(|| {
        quote! {
            impl ::core::clone::Clone for #resource {
                fn clone(&self) -> Self {
                    Self(::core::clone::Clone::clone(&self.0))
                }
            }
        }
    });
    Ok(quote! {
        #block

        /// A resource wraps its model: what a response serializes in place of the model, which it reaches through `Deref`.
        pub struct #resource(pub #model);

        #clone

        impl ::core::ops::Deref for #resource {
            type Target = #model;

            fn deref(&self) -> &#model {
                &self.0
            }
        }

        impl ::core::convert::From<#model> for #resource {
            fn from(model: #model) -> Self {
                Self(model)
            }
        }

        /// A model's columns, then its accessors marked `#[append]` that the view shows.
        #[derive(::serde::Serialize, ::schemars::JsonSchema)]
        #[schemars(rename = #schema)]
        #transform
        #rename_all
        pub struct #json<'json> {
            #[serde(flatten, serialize_with = #columns)]
            #[schemars(schema_with = #shadow)]
            item: &'json #model,
            #(#fields,)*
        }

        impl<'json> #json<'json> {
            pub fn new(resource: &'json #resource, view: &'json #view) -> Self {
                let show = |key: &str| view.visible(key);
                let _ = &show;
                Self { item: &resource.0, #(#inits,)* }
            }
        }

        impl Scope for #view {
            fn scope<R>(&self, f: impl FnOnce() -> R) -> R {
                #view::scope(self, f)
            }
        }

        const _: () = {
            ::scoped_tls::scoped_thread_local!(static VIEW: #view);
            ::std::thread_local! {
                static DEFAULT: #view = <#view as ::core::default::Default>::default();
            }

            impl #view {
                /// Runs `f` with this view given to the resources it serializes, as `Json` does in `into_response`.
                pub fn scope<R>(&self, f: impl FnOnce() -> R) -> R {
                    VIEW.set(self, f)
                }
            }

            #schema_impl

            impl ::serde::Serialize for #resource {
                fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> ::core::result::Result<S::Ok, S::Error> {
                    if !VIEW.is_set() {
                        return DEFAULT.with(|view| #json::new(self, view).serialize(serializer));
                    }
                    VIEW.with(|view| #json::new(self, view).serialize(serializer))
                }
            }
        };
    })
}

#[cfg(test)]
mod tests {
    use super::Options;
    use quote::quote;

    fn parse(tokens: proc_macro2::TokenStream) -> Result<Options, String> {
        syn::parse2::<Options>(tokens).map_err(|error| error.to_string())
    }

    #[test]
    fn the_model_is_required_and_named_in_the_error() {
        assert!(parse(quote!(view = ThingView)).err().is_some_and(|error| error.contains("expected `model = ModelType`")));
    }

    #[test]
    fn the_view_is_required_and_named_in_the_error() {
        assert!(parse(quote!(model = Thing)).err().is_some_and(|error| error.contains("expected `view = ViewType`")));
    }

    #[test]
    fn clone_is_a_bare_flag_that_is_off_unless_written() {
        let with = parse(quote!(view = ThingView, model = Thing, clone)).expect("a resource with clone");
        let without = parse(quote!(view = ThingView, model = Thing)).expect("a resource without clone");
        assert!(with.clone);
        assert!(!without.clone);
    }

    #[test]
    fn an_unknown_key_is_listed_in_the_error() {
        let error = parse(quote!(view = ThingView, model = Thing, colour = red)).err();
        assert_eq!(error.as_deref(), Some("expected `view`, `model`, `rename_all`, `schema`, `transform` or `clone`"));
    }
}
