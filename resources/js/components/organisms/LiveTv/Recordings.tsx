import { For, createResource } from 'solid-js';
import { Recordings_folders, Recordings_recordings } from '../../../api/apis/Recordings';
import type { RecordingsRecordingsData } from '../../../api/types.gen';
import { FIELDS, IMAGE_QUERY } from '../../../lib/api';
import Row from '../../molecules/Row';
import { listItems, type Entry } from '../../../lib/items';

type Load = () => Promise<{ Items: Entry[] }>;
type Shape = 'backdrop' | 'portrait';

const recordings = (query: NonNullable<RecordingsRecordingsData['query']>): Load => () =>
    Recordings_recordings({ query: { fields: FIELDS, ...IMAGE_QUERY, enableTotalRecordCount: false, ...query } });

const SECTIONS: [string, Shape, Load][] = [
    ['Enregistrements en cours', 'backdrop', recordings({ isInProgress: true })],
    ['Épisodes', 'backdrop', recordings({ isSeries: true })],
    ['Films', 'portrait', recordings({ isMovie: true })],
    ['Sport', 'backdrop', recordings({ isSports: true })],
    ['Enfants', 'backdrop', recordings({ isKids: true })],
    ["Dossiers d'enregistrement", 'backdrop', () => Recordings_folders()],
];

function Shelf(props: { title: string; shape: Shape; load: Load }) {
    const [items] = createResource(() => listItems(props.load()));
    return <Row title={props.title} items={items() ?? []} shape={props.shape} />;
}

/** The "Enregistrements" tab: what records now, the recordings by kind, and the recording folders. */
export default function Recordings() {
    return (
        <>
            <For each={SECTIONS}>{([title, shape, load]) => <Shelf title={title} shape={shape} load={load} />}</For>
        </>
    );
}
