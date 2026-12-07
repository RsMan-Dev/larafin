import { Shows_nextUp, Shows_seasons } from '../../../api/apis/Shows';
import type { Item } from '../../../api/types.gen';
import Shelf from '../../molecules/Shelf';

/** Next episode and seasons of a series. */
export default function Series(props: { item: Item }) {
    return (
        <>
            <Shelf title="À suivre" load={() => Shows_nextUp({ query: { seriesId: props.item.Id } })} shape="backdrop" />
            <Shelf title="Saisons" load={() => Shows_seasons({ path: { seriesId: props.item.Id } })} />
        </>
    );
}
