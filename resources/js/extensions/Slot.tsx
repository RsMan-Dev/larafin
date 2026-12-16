import { createEffect, For, onCleanup, onMount } from 'solid-js';
import { registered, want, type Render } from './slots';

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
                // A failing extension cleanup must not stop the page change that runs it.
                try {
                    if (typeof undo === 'function') undo();
                } catch (error) {
                    console.error(`extension ${props.id}`, error);
                }
                el.textContent = ''; // replaceChildren is Chrome 86+; the WebView runs Chrome 61.
            });
        }),
    );
    return <div ref={el} class={props.class ?? 'contents'} data-extension={props.id} />;
}

/** A named emplacement the extensions draw into; renders nothing while none does. `when` asks for them once it is true (a hidden drawer). */
export default function Slot(props: { name: string; ctx?: unknown; class?: string; when?: () => boolean }) {
    if (props.when) createEffect(() => props.when!() && want(props.name));
    else want(props.name);
    return <For each={registered(props.name)}>{(e) => <Mount id={e.id} use={e.use} ctx={props.ctx} class={props.class} />}</For>;
}
