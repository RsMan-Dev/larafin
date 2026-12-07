import { createResource, Show } from 'solid-js';
import type { CardShape } from '../../types';
import type { Entry } from '../../lib/items';
import Grid from '../atoms/Grid';
import Row from './Row';

/** A row or a grid fed by one API call; renders nothing when empty. */
export default function Shelf(props: {
    title: string;
    load: () => Promise<Entry[]>;
    shape?: CardShape;
    grid?: boolean;
}) {
    const [res] = createResource(() => props.load());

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
