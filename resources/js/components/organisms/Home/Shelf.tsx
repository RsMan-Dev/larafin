import { createResource, createSignal } from 'solid-js';
import { createViewportObserver } from '@solid-primitives/intersection-observer';
import Skeleton from '../../atoms/Skeleton';
import Row from '../../molecules/Row';
import type { Entry } from '../../../lib/items';
import type { CardShape } from '../../../types';

const SKELETON = Array.from({ length: 6 }, (_, i): Entry => ({ Id: `${i}`, Name: '', ServerId: '', Type: 'Genre', MediaType: '', ImageBlurHashes: {} }));

/** The items of a list call; an empty list when it fails, so a row just hides. */
export const shelfItems = (call: Promise<{ Items: Entry[] }>) => call.then((r) => r.Items, () => []);

/** A home row: skeleton cards until it comes within 200px of the viewport, then its items; nothing when empty. */
export function Shelf(props: { title: string; href?: string; shape: CardShape; load: () => Promise<Entry[]> }) {
    const [near, setNear] = createSignal(false);
    const [observe, { remove }] = createViewportObserver({ rootMargin: '200px 0px' });
    const [items] = createResource(near, () => props.load().catch(() => []));
    return (
        <Row
            ref={(el) =>
                observe(el, (e) => {
                    if (!e.isIntersecting) return;
                    remove(el);
                    setNear(true);
                })
            }
            title={props.title}
            href={props.href}
            shape={props.shape}
            items={items() ?? SKELETON}
            card={items() ? undefined : () => <Skeleton shape={props.shape} />}
        />
    );
}
