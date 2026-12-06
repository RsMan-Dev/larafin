import { For, Show } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import type { BaseItem } from '../../types';
import Icon from '../Icon';

type Person = NonNullable<BaseItem['People']>[number];

/** Cast and crew avatars in a horizontal scroller, each linking to the person. */
const BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';

export default function Cast(props: { people: Person[]; title?: string }) {
    return (
        <Show when={props.people.length > 0}>
            <section class="mb-10">
                <div class="pt-[0.75rem] pb-[0.3rem]">
                    <h2 class="text-[1.5rem] font-semibold">{props.title ?? 'Distribution & équipe'}</h2>
                </div>
                <div class="scroller flex space-x-[0.75rem] overflow-x-auto py-[0.375rem]">
                    <For each={props.people}>
                        {(p) => (
                            <Link href={`/web/items/${p.Id}`} class="focusable flex w-[11.5rem] shrink-0 flex-col max-md:w-[6.75rem]" data-nav>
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
                                <span class="mt-[0.75rem] truncate text-center">{p.Name}</span>
                                <span class="truncate text-center text-[0.86rem] text-muted">{p.Role || p.Type}</span>
                            </Link>
                        )}
                    </For>
                </div>
            </section>
        </Show>
    );
}
