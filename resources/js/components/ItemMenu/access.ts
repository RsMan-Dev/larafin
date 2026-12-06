import { api, userId } from '../../api';

export type Access = {
    admin: boolean;
    collections: boolean;
    subtitles: boolean;
    liveTv: boolean;
    download: boolean;
};

let cached: Promise<Access> | undefined;

/** Role and rights of the signed-in user, read once from its policy. */
export function access(): Promise<Access> {
    if (cached) return cached;
    cached = api<{ Policy: Record<string, boolean> }>(`/Users/${userId()}`).then(({ Policy: p }) => ({
        admin: !!p.IsAdministrator,
        collections: !!p.IsAdministrator || !!p.EnableCollectionManagement,
        subtitles: !!p.IsAdministrator || !!p.EnableSubtitleManagement,
        liveTv: !!p.EnableLiveTvManagement,
        download: !!p.EnableContentDownloading,
    }));
    return cached;
}
