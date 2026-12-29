use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{add_path, contents, default_browser, destroy, drives, index, options, parent, remove_path, rename, store, update_path, validate};

/// The `Environment` routes answer without a sign-in: their handlers check the request themselves, as Jellyfin's do.
pub(crate) fn routes(route: &mut Router) {
    route.get("/Environment/DirectoryContents", api(contents));
    route.get("/Environment/Drives", api(drives));
    route.get("/Environment/DefaultDirectoryBrowser", api(default_browser));
    route.get("/Environment/ParentPath", api(parent));
    route.post("/Environment/ValidatePath", api(validate));
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Library/VirtualFolders", api(index));
        route.post("/Library/VirtualFolders", api(store));
        route.delete("/Library/VirtualFolders", api(destroy));
        route.post("/Library/VirtualFolders/Name", api(rename));
        route.post("/Library/VirtualFolders/Paths", api(add_path));
        route.delete("/Library/VirtualFolders/Paths", api(remove_path));
        route.post("/Library/VirtualFolders/Paths/Update", api(update_path));
        route.post("/Library/VirtualFolders/LibraryOptions", api(options));
    });
}
