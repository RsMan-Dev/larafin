import type { CardShape } from '../../types';
import type { Family } from '../../lib/shapes';

/** A card-sized placeholder shown while a list loads; `nav`: the remote can land on it, its row hands the focus on to the first card. */
export default function Skeleton(props: { shape?: CardShape; family?: Family; nav?: boolean }) {
    const shape = () => props.shape ?? (props.family === 'wide' ? 'backdrop' : 'portrait');
    return <div class="skeleton" data-shape={shape()} data-nav={props.nav ? '' : undefined} tabindex={props.nav ? -1 : undefined} />;
}
