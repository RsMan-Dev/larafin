import { For, Show } from 'solid-js';
import { Link } from '../../../lib/inertia';
import type { Item } from '../../../api/types.gen';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';

type Person = NonNullable<Item['People']>[number];

/** Cast and crew avatars in a horizontal scroller, each linking to the person. */
const BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';

export default function Cast(props: { people: Person[]; title?: string }) {
    return (
        <>
            {
        props.people.length > 0 && (
            <section class="mb-10">
                <h2 class="pt-3 pb-[0.3rem] text-[1.5rem] font-semibold">{props.title ?? t('item.details.cast.title')}</h2>
                <ul class="scroller flex space-x-3 overflow-x-auto py-1.5">
                    <For each={props.people}>
                        {(p) => (
                            <li>
                                <Link href={`/web/items/${p.Id}`} class="focusable flex w-[11.5rem] shrink-0 flex-col max-md:w-[6.75rem]" data-nav>
                                    <div class="rounded-2xl" data-cursor>
                                        <Show
                                            when={p.PrimaryImageTag}
                                            fallback={<Icon name="person" size={48} class="grid aspect-square w-full place-items-center rounded-2xl border border-edge bg-raised text-white/25" />}
                                        >
                                            {(tag) => (
                                                <img
                                                    src={`/Items/${p.Id}/Images/Primary?fillWidth=200&quality=96&tag=${tag()}`}
                                                    alt=""
                                                    loading="lazy"
                                                    class="aspect-square w-full rounded-2xl border border-edge bg-raised object-cover"
                                                    // A missing picture leaves the plain frame instead of a broken-image icon.
                                                    onError={(e) => (e.currentTarget.src = BLANK)}
                                                />
                                            )}
                                        </Show>
                                    </div>
                                    <span class="mt-3 truncate text-center">{p.Name}</span>
                                    <span class="truncate text-center text-[0.86rem] text-muted">{p.Role || p.Type}</span>
                                </Link>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        )
            }
        </>
    );
}
