import type { Resource } from 'solid-js';
import Skeleton from '../../atoms/Skeleton';
import Row from '../../molecules/Row';
import type { BaseItem, CardShape } from '../../../types';

const SKELETON = Array.from({ length: 6 }, (_, i) => ({ Id: `${i}`, Name: '', Type: '' }) as BaseItem);

/** A shelf fed by a resource: skeleton cards while loading, nothing when empty. */
export function Shelf(props: { title: string; href?: string; shape: CardShape; res: Resource<BaseItem[]> }) {
    const items = () => (props.res.loading ? SKELETON : (props.res() ?? []));
    return (
        <Row
            title={props.title}
            href={props.href}
            shape={props.shape}
            items={items()}
            card={props.res.loading ? () => <Skeleton shape={props.shape} /> : undefined}
        />
    );
}
