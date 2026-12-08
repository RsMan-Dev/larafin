use laravel::db::Transaction;

/// Jellyfin's `NormalizationGain`: a track's or an album's ReplayGain in dB, read from the file's tags.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.double("normalization_gain").nullable();
    })
    .await
}
