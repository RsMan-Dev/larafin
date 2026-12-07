import { localPref } from '../../../lib/prefs';
import { userId } from '../../../lib/api';

export type ViewSettings = {
    ImageType: 'Primary' | 'Banner' | 'Disc' | 'Logo' | 'Thumb';
    ViewMode: 'grid' | 'list';
    ShowTitle: boolean;
    ShowYear: boolean;
    CardLayout: boolean;
};

export type ViewTab = string;

export type CardLook = {
    shape: 'portrait' | 'backdrop' | 'square' | 'banner';
    image: ViewSettings['ImageType'];
    framed: boolean;
    title: boolean;
    year: boolean;
};

const TABS: Record<string, ViewTab> = {
    Movie: 'movies',
    Series: 'series',
    Episode: 'episodes',
    Audio: 'songs',
    MusicAlbum: 'albums',
    MusicArtist: 'artists',
    BoxSet: 'collections',
    Playlist: 'playlists',
};

const NO_IMAGE_TYPE: ViewTab[] = ['episodes', 'artists', 'albumartists', 'albums'];

/** Tab of a Browse view, mirroring the LibraryTab values of the reference. */
export function viewTab(o: { types?: string; favorite?: boolean }): ViewTab {
    if (o.favorite) return 'favorites';
    return TABS[o.types ?? ''] ?? 'videos';
}

export const viewKey = (tab: ViewTab, libraryId: string): string => `view:${tab} - ${libraryId}`;

export function defaultSettings(tab: ViewTab): ViewSettings {
    return { ImageType: 'Primary', ViewMode: tab === 'songs' ? 'list' : 'grid', ShowTitle: true, ShowYear: false, CardLayout: false };
}

/** Reads the saved settings; invalid JSON or missing fields fall back to the defaults. */
export function loadSettings(tab: ViewTab, libraryId: string): ViewSettings {
    const def = defaultSettings(tab);
    try {
        return { ...def, ...JSON.parse(localPref(viewKey(tab, libraryId), 'null')) };
    } catch {
        return def;
    }
}

/** Written under the same key as localPref, which has no setter: the prefix is rebuilt here. */
export function saveSettings(tab: ViewTab, libraryId: string, s: ViewSettings): void {
    localStorage.setItem(`larafin-${userId()}-${viewKey(tab, libraryId)}`, JSON.stringify(s));
}

export const imageTypeVisible = (tab: ViewTab): boolean => !NO_IMAGE_TYPE.includes(tab);

const PORTRAIT = ['movies', 'series', 'collections', 'favorites', 'videos'];
const SQUARE = ['songs', 'albums', 'artists', 'albumartists', 'playlists'];

export function cardLook(s: ViewSettings, tab: ViewTab): CardLook {
    const visible = imageTypeVisible(tab);
    const image = visible ? s.ImageType : 'Primary';
    const shape =
        image === 'Banner' ? 'banner'
        : image === 'Thumb' || image === 'Logo' ? 'backdrop'
        : image === 'Disc' ? 'square'
        : PORTRAIT.includes(tab) ? 'portrait'
        : SQUARE.includes(tab) ? 'square'
        : 'backdrop';
    return { shape, image, framed: s.CardLayout, title: s.ShowTitle, year: visible && s.ShowYear };
}
