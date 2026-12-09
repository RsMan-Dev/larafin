import type { CardShape } from '../../types';

/** A card-sized placeholder shown while a list loads; `nav`: the remote can land on it, its row hands the focus on to the first card. */
export default function Skeleton(props: { shape: CardShape; nav?: boolean }) {
    return <div class="skeleton" data-shape={props.shape} data-nav={props.nav ? '' : undefined} tabindex={props.nav ? -1 : undefined} />;
}
