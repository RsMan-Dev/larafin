import { For, createResource } from 'solid-js';
import { Recordings_folders, Recordings_recordings } from '../../../api/apis/Recordings';
import { FIELDS, IMAGE_QUERY } from '../../../lib/api';
import Row from '../../molecules/Row';
import type { CardShape } from '../../../types';
import { listItems, type Entry } from '../../../lib/items';
import { t } from '../../../lib/i18n';

/** The recordings shelves, keyed by the filter each one sets. */
const KINDS = { isInProgress: 'library.livetv.recordingNow', isSeries: 'library.livetv.episodes', isMovie: 'library.livetv.movies', isSports: 'library.livetv.sports', isKids: 'library.livetv.kids' };

// Not molecules/Shelf: its grid would weigh on the Live TV page.
function Shelf(props: { title: string; shape: CardShape; load: () => Promise<{ Items: Entry[] }> }) {
    const [items] = createResource(() => listItems(props.load()));
    return <Row title={props.title} items={items() ?? []} shape={props.shape} />;
}

/** The "Enregistrements" tab: what records now, the recordings by kind, and the recording folders. */
export default function Recordings() {
    return (
        <>
            <For each={Object.entries(KINDS)}>
                {([flag, title]) => (
                    <Shelf
                        title={t(title)}
                        shape={flag === 'isMovie' ? 'portrait' : 'backdrop'}
                        load={() => Recordings_recordings({ query: { fields: FIELDS, ...IMAGE_QUERY, enableTotalRecordCount: false, [flag]: true } })}
                    />
                )}
            </For>
            <Shelf title={t('library.livetv.recordingFolders')} shape="backdrop" load={Recordings_folders} />
        </>
    );
}
