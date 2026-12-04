import { For } from 'solid-js';
import type { BaseItem, CardShape } from '../types';
import Card from './Card';

/** A responsive grid of cards; each card stretches to its column. */
export default function Grid(props: { items: BaseItem[]; shape?: CardShape }) {
    const shape = props.shape ?? 'portrait';

    return (
        <div
            class="grid [&>*]:!w-full"
            style={{
                'grid-template-columns': `repeat(auto-fill, minmax(var(--card-${shape}), 1fr))`,
                gap: '1rem 0.6rem',
            }}
        >
            <For each={props.items}>{(item) => <Card item={item} shape={shape} />}</For>
        </div>
    );
}
