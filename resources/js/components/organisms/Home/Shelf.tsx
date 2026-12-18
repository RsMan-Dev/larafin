import { createResource, createSignal } from 'solid-js';
import { createViewportObserver } from '@solid-primitives/intersection-observer';
import Skeleton from '../../atoms/Skeleton';
import Row from '../../molecules/Row';
import type { Entry } from '../../../lib/items';
import type { Family } from '../../../lib/shapes';
import type { MenuContext } from '../ItemMenu/commands';

const SKELETON = Array.from({ length: 6 }, (_, i): Entry => ({ Id: `${i}`, Name: '', ServerId: '', Type: 'Genre', MediaType: '', ImageBlurHashes: {} }));

/** A home row: skeleton cards until it comes within a screen of the viewport (a held key must find its cards), then its items; nothing when empty. */
export function Shelf(props: { title: string; href?: string; family: Family; load: () => Promise<Entry[] | { Items: Entry[] }>; menu?: MenuContext }) {
    const [near, setNear] = createSignal(false);
    const [observe, { remove }] = createViewportObserver({ rootMargin: '100% 0px' });
    const [items, { refetch }] = createResource(near, () => props.load().then((r) => ('Items' in r ? r.Items : r), () => []));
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
            family={props.family}
            menu={props.menu && { ...props.menu, refresh: refetch }}
            items={items() ?? SKELETON}
            card={items() ? undefined : () => <Skeleton family={props.family} nav />}
        />
    );
}
