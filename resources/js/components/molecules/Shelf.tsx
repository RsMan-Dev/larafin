import { createResource } from 'solid-js';
import type { CardShape } from '../../types';
import type { Entry } from '../../lib/items';
import Grid from '../atoms/Grid';
import Row from './Row';

/** A row or a grid fed by one API call; renders nothing when empty. */
export default function Shelf(props: {
    title: string;
    load: () => Promise<Entry[] | { Items: Entry[] }>;
    shape?: CardShape;
    grid?: boolean;
}) {
    const [res] = createResource(() => props.load().then((r) => ('Items' in r ? r.Items : r), () => []));

    return (
        props.grid ? (
            !!res()?.length && (
                <section class="mb-10">
                    <h2 class="mb-3 text-[1.4rem] font-semibold">{props.title}</h2>
                    <Grid items={res() ?? []} shape={props.shape} />
                </section>
            )
        ) : (
            <Row title={props.title} items={res() ?? []} shape={props.shape} />
        )
    );
}
