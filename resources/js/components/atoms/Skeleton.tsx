import type { CardShape } from '../../types';

/** A card-sized placeholder shown while a list loads. */
export default function Skeleton(props: { shape: CardShape }) {
    return <div class="skeleton" data-shape={props.shape} />;
}
