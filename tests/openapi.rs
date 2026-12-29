use aide::openapi::{Operation, ReferenceOr};
use larafin_openapi::spec;
use laravel::testing::prelude::*;

#[laravel::test]
async fn public_system_info_is_a_described_get(app: Application) -> laravel::Result<()> {
    let document = spec(&app, "1.0.0".into());
    let paths = document.paths.expect("the document has paths");
    let Some(ReferenceOr::Item(item)) = paths.paths.get("/System/Info/Public") else { panic!("no /System/Info/Public path") };
    let get: &Operation = item.get.as_ref().expect("a GET operation");
    assert_eq!(get.operation_id.as_deref(), Some("System_publicInfo"));
    assert_eq!(get.tags, ["System"]);
    Ok(())
}
