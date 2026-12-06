import type { Resource } from 'solid-js';
import { api } from '../../../lib/api';
import { SIZE } from '../../molecules/Card';
import Row from '../../molecules/Row';
import type { BaseItem, CardShape, ItemsResult } from '../../../types';

const SKELETON = Array.from({ length: 6 }, (_, i) => ({ Id: `${i}`, Name: '', Type: '' }) as BaseItem);

const placeholder = (shape: CardShape) => () => {
    const [w, h] = SIZE[shape];
    return (
        <div class="shrink-0 rounded-lg bg-raised" style={{ width: `var(--card-${shape})`, 'aspect-ratio': `${w} / ${h}` }} />
    );
};

export const list = (path: string, query: Record<string, string | number | boolean>) =>
    api<ItemsResult>(path, { query }).then((r) => r.Items, () => []);

/** A shelf fed by a resource: skeleton cards while loading, nothing when empty. */
export function Shelf(props: { title: string; href?: string; shape: CardShape; res: Resource<BaseItem[]> }) {
    const items = () => (props.res.loading ? SKELETON : (props.res() ?? []));
    return (
        <Row
            title={props.title}
            href={props.href}
            shape={props.shape}
            items={items()}
            card={props.res.loading ? placeholder(props.shape) : undefined}
        />
    );
}
