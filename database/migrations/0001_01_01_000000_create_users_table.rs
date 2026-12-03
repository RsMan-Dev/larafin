use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.uuid("id").primary();
            table.string("name").unique();
            table.string("password");
            table.boolean("is_admin").default(false);
            table.boolean("is_disabled").default(false);
            table.json("policy").nullable();
            table.json("configuration").nullable();
            table.timestamp("last_login_at").nullable();
            table.timestamp("last_activity_at").nullable();
            table.remember_token();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("sessions", |table| {
            table.string("id").primary();
            table.uuid("user_id").nullable().index();
            table.string("ip_address").length(45).nullable();
            table.text("user_agent").nullable();
            table.long_text("payload");
            table.timestamp("last_activity").index();
        })
        .await
}
