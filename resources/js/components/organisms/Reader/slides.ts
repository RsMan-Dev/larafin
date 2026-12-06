import { userId } from '../../../lib/api';
import { Items_indexUsersByUserId, Items_showForUser } from '../../../api/apis/Items';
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
        const item = await Items_showForUser({ path: { user_id: userId(), id } });
        const parentId = 'ParentId' in item ? item.ParentId : null;
        ids = parentId
            ? (
                  await Items_indexUsersByUserId({
                      path: { user_id: userId() },
                      query: {
                          parent_id: parentId,
                          include_item_types: 'Photo',
                          sort_by: 'SortName',
                          sort_order: 'Ascending',
                          limit: 1000,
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
