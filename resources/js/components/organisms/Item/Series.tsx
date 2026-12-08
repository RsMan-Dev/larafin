import { Shows_nextUp, Shows_seasons } from '../../../api/apis/Shows';
import type { Item } from '../../../api/types.gen';
import Shelf from '../../molecules/Shelf';
import { t } from '../../../lib/i18n';

/** Next episode and seasons of a series. */
export default function Series(props: { item: Item }) {
    return (
        <>
            <Shelf title={t('item.details.series.nextUp')} load={() => Shows_nextUp({ query: { seriesId: props.item.Id } })} shape="backdrop" />
            <Shelf title={t('item.details.series.seasons')}load={() => Shows_seasons({ path: { seriesId: props.item.Id } })} />
        </>
    );
}
