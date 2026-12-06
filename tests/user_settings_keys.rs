use app::models::{User, UserPolicy};
use laravel::db::{self, col};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{json, Value};

#[laravel::test]
async fn snake_case_policy_keys_read_back_as_jellyfin_names_once_renamed(_app: Application) -> laravel::Result<()> {
    let user = create!(User { name: "bob", password: "password" }).await?;
    db::table("users").filter(col("id").eq(user.id)).update(db::values! { policy: json!({ "is_administrator": true, "is_hidden": false, "blocked_tags": ["adult"] }) }).await?;
    let mut stored: Value = db::table("users").value("policy").await?.expect("the user has a policy");
    User::rename_keys(stored.as_object_mut().unwrap());
    db::table("users").filter(col("id").eq(user.id)).update(db::values! { policy: stored }).await?;
    let policy: UserPolicy = db::table("users").value("policy").await?.expect("the user has a policy");
    assert!(policy.is_administrator);
    assert!(!policy.is_hidden);
    assert_eq!(policy.blocked_tags, ["adult"]);
    Ok(())
}
