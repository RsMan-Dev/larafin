import { For, Show } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import type { BaseItem } from '../../types';
import Icon from '../Icon';

type Person = NonNullable<BaseItem['People']>[number];

/** Cast and crew avatars in a horizontal scroller, each linking to the person. */
const BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';

export default function Cast(props: { people: Person[] }) {
    return (
        <Show when={props.people.length > 0}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">Distribution & équipe</h2>
                <div class="scroller flex gap-4 overflow-x-auto pb-2">
                    <For each={props.people}>
                        {(p) => (
                            <Link href={`/web/items/${p.Id}`} class="focusable flex w-28 shrink-0 flex-col items-center gap-1 rounded-lg text-center" data-nav>
                                <Show
                                    when={p.PrimaryImageTag}
                                    fallback={<Icon name="person" size={48} class="grid h-28 w-28 place-items-center rounded-full bg-raised text-white/25" />}
                                >
                                    {(tag) => (
                                        <img
                                            src={`/Items/${p.Id}/Images/Primary?fillWidth=200&quality=96&tag=${tag()}`}
                                            alt=""
                                            loading="lazy"
                                            class="h-28 w-28 rounded-full bg-raised object-cover"
                                            // A missing picture leaves the plain circle instead of a broken-image frame.
                                            onError={(e) => (e.currentTarget.src = BLANK)}
                                        />
                                    )}
                                </Show>
                                <span class="text-sm">{p.Name}</span>
                                <span class="text-xs text-muted">{p.Role || p.Type}</span>
                            </Link>
                        )}
                    </For>
                </div>
            </section>
        </Show>
    );
}
