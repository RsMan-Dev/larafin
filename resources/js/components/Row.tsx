import { For, Show } from 'solid-js';
import Card from './Card';
import type { Card as CardData } from '../types';

export default function Row(props: { title: string; cards: CardData[] }) {
    return (
        <Show when={props.cards.length > 0}>
            <section class="mb-10">
                <h2 class="section-title">{props.title}</h2>
                <div class="scroller -mx-4 flex gap-5 overflow-x-auto px-4 pt-2 pb-6 sm:-mx-12 sm:px-12">
                    <For each={props.cards}>{(card) => <Card card={card} />}</For>
                </div>
            </section>
        </Show>
    );
}
