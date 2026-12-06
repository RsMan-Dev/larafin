import { userId } from '../../../lib/api';
import type { BaseItem } from '../../../types';
import Shelf from '../../molecules/Shelf';

/** Next episode and seasons of a series. */
export default function Series(props: { item: BaseItem }) {
    return (
        <>
            <Shelf title="À suivre" path="/Shows/NextUp" query={{ SeriesId: props.item.Id, userId: userId() }} shape="backdrop" />
            <Shelf title="Saisons" path={`/Shows/${props.item.Id}/Seasons`} query={{ userId: userId() }} />
        </>
    );
}
