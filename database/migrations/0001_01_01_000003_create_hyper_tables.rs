use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("hyper_kv", |table| {
            table.string("k").primary();
            table.long_text("v");
            table.big_integer("expires_at").nullable();
        })
        .await?;

    tx.schema()
        .create("hyper_zset", |table| {
            table.id();
            table.string("k").index();
            table.text("member");
            table.big_integer("score_micros").index();
        })
        .await?;

    tx.schema()
        .create("hyper_logs", |table| {
            table.id();
            table.string("level").index();
            table.string("channel").index();
            table.text("message");
            table.long_text("fields").nullable();
            table.timestamp("created_at").index();
        })
        .await?;

    tx.schema()
        .create("hyper_plugins", |table| {
            table.string("id").primary();
            table.string("name");
            table.string("version").nullable();
            table.string("status").nullable();
            table.boolean("enabled").default(true);
            table.timestamp("updated_at");
        })
        .await
}
