import { createEffect, For, onCleanup, onMount } from 'solid-js';
import { registered, type Render } from './slots';

function Mount(props: { id: string; use: Render; ctx: unknown; class?: string }) {
    let el!: HTMLDivElement;
    onMount(() =>
        createEffect(() => {
            const ctx = props.ctx;
            let undo: void | (() => void);
            try {
                undo = props.use(el, ctx);
            } catch (error) {
                console.error(`extension ${props.id}`, error);
            }
            onCleanup(() => {
                if (typeof undo === 'function') undo();
                el.replaceChildren();
            });
        }),
    );
    return <div ref={el} class={props.class ?? 'contents'} data-extension={props.id} />;
}

/** A named emplacement the extensions draw into; renders nothing while none does. */
export default function Slot(props: { name: string; ctx?: unknown; class?: string }) {
    return <For each={registered(props.name)}>{(e) => <Mount id={e.id} use={e.use} ctx={props.ctx} class={props.class} />}</For>;
}
