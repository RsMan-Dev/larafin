use larafin_jobs::{LibraryChanged, ScanLibrary};
use laravel::queue::Job;
use laravel::str::Uuid;
use laravel::testing::prelude::*;

/// Two changes of one library are two pushes with the same debounce ID, which the queue keeps to its latest dispatch.
#[laravel::test]
async fn changes_of_one_library_share_a_debounce_id(_app: Application) -> laravel::Result<()> {
    let queue = laravel::queue::fake();
    let library_id = Uuid::from_u128(7);
    LibraryChanged { library_id }.dispatch().await?;
    LibraryChanged { library_id }.dispatch().await?;
    queue.assert_pushed_times::<LibraryChanged>(2);
    assert_eq!(queue.pushed::<LibraryChanged>().iter().map(|p| p.job().debounce_id()).collect::<Vec<_>>(), [library_id.to_string(), library_id.to_string()]);
    queue.assert_not_pushed::<ScanLibrary>();
    Ok(())
}
