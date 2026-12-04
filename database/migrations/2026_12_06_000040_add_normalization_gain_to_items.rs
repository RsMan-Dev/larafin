use laravel::db::AnyTransaction;

/// Jellyfin's `NormalizationGain`: a track's or an album's ReplayGain in dB, read from the file's tags.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.double("normalization_gain").nullable();
    })
    .await
}
