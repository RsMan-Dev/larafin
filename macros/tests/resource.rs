//! The resource `#[serialize_extension]` generates for a model: the model's columns, the accessors the view shows, and the
//! view a `scope` gives them. The model is a small one shaped as the app's, `Thing`, and `ThingResource` its resource.
use larafin_macros::{extend_serialize, serialize_extension};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The app's `Scope` trait, which the generated code names: the caller imports it beside the view.
pub trait Scope {
    fn scope<R>(&self, f: impl FnOnce() -> R) -> R;
}

#[derive(Default)]
pub struct ThingView {
    pub prefix: String,
    pub show_secret: bool,
}

impl ThingView {
    pub fn visible(&self, key: &str) -> bool {
        key != "Secret" || self.show_secret
    }
}

#[extend_serialize]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Thing {
    pub id: u32,
    pub name: String,
    pub note: Option<String>,
}

#[serialize_extension(view = ThingView, model = Thing, rename_all = "PascalCase", clone)]
impl ThingResource {
    #[append]
    fn label(&self, view: &ThingView) -> String {
        format!("{}{}", view.prefix, self.name)
    }

    #[append(when)]
    fn secret(&self) -> &'static str {
        "hush"
    }

    #[append]
    fn nickname(&self) -> Option<&str> {
        self.note.as_deref()
    }

    #[append(null)]
    fn maybe(&self) -> Option<&str> {
        None
    }
}

fn thing(note: Option<&str>) -> ThingResource {
    ThingResource::from(Thing { id: 7, name: "Ada".to_owned(), note: note.map(str::to_owned) })
}

fn json_of(resource: &ThingResource) -> Value {
    serde_json::to_value(resource).unwrap()
}

#[test]
fn outside_a_scope_the_default_view_writes_the_columns_then_the_accessors() {
    assert_eq!(json_of(&thing(None)), json!({"Id": 7, "Name": "Ada", "Note": null, "Label": "Ada", "Maybe": null}));
}

#[test]
fn a_scope_gives_the_resource_its_view() {
    let view = ThingView { prefix: "Dr ".to_owned(), show_secret: true };
    let value = view.scope(|| json_of(&thing(None)));
    assert_eq!(value["Label"], "Dr Ada");
    assert_eq!(value["Secret"], "hush");
}

#[test]
fn a_conditional_accessor_is_absent_when_the_view_does_not_show_it() {
    let view = ThingView { prefix: String::new(), show_secret: false };
    let value = view.scope(|| json_of(&thing(None)));
    assert!(value.get("Secret").is_none());
}

#[test]
fn an_absent_option_accessor_is_omitted_while_a_null_one_is_written() {
    let value = json_of(&thing(None));
    assert!(value.get("Nickname").is_none());
    assert_eq!(value["Maybe"], Value::Null);
}

#[test]
fn a_present_option_accessor_is_written_with_its_value() {
    let value = json_of(&thing(Some("Countess")));
    assert_eq!(value["Nickname"], "Countess");
}

#[test]
fn the_resource_reaches_its_model_through_deref() {
    let resource = thing(None);
    assert_eq!(resource.name, "Ada");
    assert_eq!(resource.0.id, 7);
}

#[test]
fn a_clone_of_the_resource_holds_an_equal_model() {
    let resource = thing(Some("Countess"));
    assert_eq!(resource.clone().0, resource.0);
}

#[test]
fn the_schema_is_named_after_the_model_and_lists_the_accessors() {
    let value = serde_json::to_value(schemars::schema_for!(ThingResource)).unwrap();
    assert_eq!(value["title"], "Thing");
    assert!(value["properties"].get("Label").is_some());
    assert!(value["properties"].get("Id").is_some());
}
