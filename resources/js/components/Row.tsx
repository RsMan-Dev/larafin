import { For, Show } from 'solid-js';
import Card from './Card';
import type { Card as CardData } from '../types';

export default function Row(props: { title: string; cards: CardData[] }) {
    return (
        <Show when={props.cards.length > 0}>
            <section class="mb-10">
                <h2 class="mb-4 text-xl font-semibold">{props.title}</h2>
                <div class="-m-2 flex gap-4 overflow-x-auto p-2">
                    <For each={props.cards}>{(card) => <Card card={card} />}</For>
                </div>
            </section>
        </Show>
    );
}
