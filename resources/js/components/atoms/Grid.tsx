import { For } from 'solid-js';
import type { JSX } from 'solid-js';
import type { Entry } from '../../lib/items';
import type { CardShape } from '../../types';
import Card from '../molecules/Card';
import type { CardLook } from '../organisms/Library/viewSettings';

/** A responsive grid of cards; each card stretches to its column. */
export default function Grid(props: { items: Entry[]; shape?: CardShape; look?: CardLook; card?: (item: Entry) => JSX.Element }) {
    const shape = props.look?.shape ?? props.shape ?? 'portrait';
    // The banner has no --card-* variable: its column is a fixed width.
    const min = shape === 'banner' ? '18rem' : `var(--card-${shape})`;

    return (
        <div
            class="grid [&>*]:!w-full"
            data-row
            style={{
                'grid-template-columns': `repeat(auto-fill, minmax(${min}, 1fr))`,
                gap: '1rem 0.6rem',
            }}
        >
            <For each={props.items}>{(item) => (props.card ? props.card(item) : <Card item={item} shape={shape} look={props.look} />)}</For>
        </div>
    );
}
