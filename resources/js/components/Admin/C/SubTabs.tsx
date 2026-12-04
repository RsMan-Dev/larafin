import { For } from 'solid-js';

/** A row of buttons switching the visible part of an admin page. */
export default function SubTabs<T extends string>(props: { tabs: [T, string][]; current: T; pick: (tab: T) => void }) {
    return (
        <div class="flex flex-wrap -ml-2 -mb-2 *:ml-2 *:mb-2">
            <For each={props.tabs}>
                {([key, label]) => (
                    <button
                        type="button"
                        class={`focusable rounded-full px-4 py-1.5 text-sm font-medium mb-2 ${props.current === key ? 'bg-soft text-ink' : 'bg-white/5 text-soft'}`}
                        data-nav
                        aria-pressed={props.current === key}
                        onClick={() => props.pick(key)}
                    >
                        {label}
                    </button>
                )}
            </For>
        </div>
    );
}
