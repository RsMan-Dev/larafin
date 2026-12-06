import { createResource, Show } from 'solid-js';
import { api } from '../../lib/api';
import type { CardShape, ItemsResult } from '../../types';
import Grid from '../atoms/Grid';
import Row from './Row';

/** A row or a grid fed by one API call; renders nothing when empty. */
export default function Shelf(props: {
    title: string;
    path: string;
    query: Record<string, string | number | boolean>;
    shape?: CardShape;
    grid?: boolean;
    /** The same call, already started by the page so it runs alongside the page's own. */
    items?: Promise<ItemsResult>;
}) {
    const [res] = createResource(() => (props.items ?? api<ItemsResult>(props.path, { query: props.query })).then((r) => r.Items, () => []));

    return (
        <Show when={props.grid} fallback={<Row title={props.title} items={res() ?? []} shape={props.shape} />}>
            <Show when={res()?.length}>
                <section class="mb-10">
                    <h2 class="mb-3 text-[1.4rem] font-semibold">{props.title}</h2>
                    <Grid items={res() ?? []} shape={props.shape} />
                </section>
            </Show>
        </Show>
    );
}
