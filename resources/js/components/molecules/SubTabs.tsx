import { For } from 'solid-js';

/** A row of buttons switching the visible part of an admin page. */
export default function SubTabs<T extends string>(props: { tabs: [T, string][]; current: T; pick: (tab: T) => void }) {
    return (
        <div class="wrap">
            <For each={props.tabs}>
                {([key, label]) => (
                    <button
                        type="button"
                        class="nav-link mb-2"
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
