import { loadUser } from '../Preferences/common';

export type Access = {
    admin: boolean;
    collections: boolean;
    subtitles: boolean;
    liveTv: boolean;
    download: boolean;
    deletion: boolean;
};

/** Role and rights of the signed-in user, from its policy. */
export function access(): Promise<Access> {
    return loadUser().then(({ Policy: p }) => ({
        admin: !!p.IsAdministrator,
        collections: !!p.IsAdministrator || !!p.EnableCollectionManagement,
        subtitles: !!p.IsAdministrator || !!p.EnableSubtitleManagement,
        liveTv: !!p.EnableLiveTvManagement,
        download: !!p.EnableContentDownloading,
        deletion: !!p.EnableContentDeletion,
    }));
}
