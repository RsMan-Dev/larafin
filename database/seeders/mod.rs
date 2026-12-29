use laravel::db::seeder;
use laravel::model::create;

use larafin_db::User;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    // User::factory().count(10).create().await?;

    create!(User::factory() {
        name: "Test User",
    })
    .await?;

    Ok(())
}
