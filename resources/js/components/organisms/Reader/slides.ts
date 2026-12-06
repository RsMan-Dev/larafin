import { api, userId } from '../../../lib/api';
import type { BaseItem, ItemsResult } from '../../../types';
import { loadUser } from '../Preferences/common';

const QUEUE = 'larafin_queue';
const AUTO = 'larafin_slideshow';
// The queue and the API ids disagree on dashes.
const bare = (id: string) => id.replace(/-/g, '');

/** The photos to show from `id`: the queue it was started from, else its folder's photos. */
export async function loadSlides(id: string): Promise<{ ids: string[]; start: number; auto: boolean }> {
    const auto = sessionStorage.getItem(AUTO) === 'auto';
    sessionStorage.removeItem(AUTO);
    let ids = JSON.parse(sessionStorage.getItem(QUEUE) ?? '[]') as string[];
    if (!ids.includes(bare(id))) {
        const item = await api<BaseItem>(`/Users/${userId()}/Items/${id}`);
        ids = item.ParentId
            ? (
                  await api<ItemsResult>(`/Users/${userId()}/Items`, {
                      query: {
                          ParentId: item.ParentId,
                          IncludeItemTypes: 'Photo',
                          SortBy: 'SortName',
                          SortOrder: 'Ascending',
                          Fields: '',
                          Limit: 1000,
                      },
                  })
              ).Items.map((photo) => photo.Id)
            : [id];
    }
    return { ids, start: Math.max(0, ids.findIndex((x) => bare(x) === bare(id))), auto };
}

// The primary image is the photo itself: jellyfin-web loads it too, sized for the screen.
export const photoUrl = (id: string, width: number): string => `/Items/${id}/Images/Primary?maxWidth=${width}&quality=90`;

export const canDownload = (): Promise<boolean> => loadUser().then((user) => !!user.Policy.EnableContentDownloading);
