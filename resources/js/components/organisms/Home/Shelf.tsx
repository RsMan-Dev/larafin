import { createResource, createSignal } from 'solid-js';
import { createViewportObserver } from '@solid-primitives/intersection-observer';
import Skeleton from '../../atoms/Skeleton';
import Row from '../../molecules/Row';
import type { BaseItem, CardShape } from '../../../types';

const SKELETON = Array.from({ length: 6 }, (_, i) => ({ Id: `${i}`, Name: '', Type: '' }) as BaseItem);

/** A home row: skeleton cards until it comes within 200px of the viewport, then its items; nothing when empty. */
export function Shelf(props: { title: string; href?: string; shape: CardShape; load: () => Promise<BaseItem[]> }) {
    const [near, setNear] = createSignal(false);
    const [observe, { remove }] = createViewportObserver({ rootMargin: '200px 0px' });
    const [items] = createResource(near, () => props.load().catch(() => []));
    const watch = (el: HTMLElement) =>
        observe(el, (e) => {
            if (!e.isIntersecting) return;
            remove(el);
            setNear(true);
        });
    return (
        <Row
            ref={watch}
            title={props.title}
            href={props.href}
            shape={props.shape}
            items={items() ?? SKELETON}
            card={items() ? undefined : () => <Skeleton shape={props.shape} />}
        />
    );
}
