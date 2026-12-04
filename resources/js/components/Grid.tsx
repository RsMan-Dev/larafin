import { For, createSignal, onCleanup, onMount } from 'solid-js';
import Card, { CARD_HEIGHT, CARD_WIDTH } from './Card';
import type { Card as CardData } from '../types';

const GAP = 16;
const ROW_HEIGHT = CARD_HEIGHT + 56;
const MARGIN = 2;

/** Windowed grid: only rows near the viewport are mounted, positioned absolutely. */
export default function Grid(props: { cards: CardData[] }) {
    let box!: HTMLDivElement;
    const [cols, setCols] = createSignal(1);
    const [offset, setOffset] = createSignal(0);
    const [scroll, setScroll] = createSignal(0);
    const [height, setHeight] = createSignal(0);

    const onScroll = () => {
        setScroll(window.scrollY);
        setHeight(window.innerHeight);
    };
    const measure = () => {
        setCols(Math.max(1, Math.floor(box.clientWidth / (CARD_WIDTH + GAP))));
        setOffset(box.getBoundingClientRect().top + window.scrollY);
        onScroll();
    };
    onMount(() => {
        measure();
        window.addEventListener('scroll', onScroll, { passive: true });
        window.addEventListener('resize', measure);
    });
    onCleanup(() => {
        window.removeEventListener('scroll', onScroll);
        window.removeEventListener('resize', measure);
    });

    const indexes = () => {
        const c = cols();
        const first = Math.max(0, Math.floor((scroll() - offset()) / ROW_HEIGHT) - MARGIN);
        const last = Math.ceil((scroll() + height() - offset()) / ROW_HEIGHT) + MARGIN;
        const from = first * c;
        const to = Math.min(props.cards.length, Math.max(0, (last + 1) * c));
        return Array.from({ length: Math.max(0, to - from) }, (_, k) => from + k);
    };

    return (
        <div
            ref={(el) => (box = el)}
            class="relative"
            style={{ height: `${Math.ceil(props.cards.length / cols()) * ROW_HEIGHT}px` }}
        >
            <For each={indexes()}>
                {(i) => (
                    <div
                        class="absolute"
                        style={{
                            left: `${(i % cols()) * (CARD_WIDTH + GAP)}px`,
                            top: `${Math.floor(i / cols()) * ROW_HEIGHT}px`,
                        }}
                    >
                        <Card card={props.cards[i]} />
                    </div>
                )}
            </For>
        </div>
    );
}
