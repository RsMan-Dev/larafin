import { onCleanup, onMount } from 'solid-js';
import AppShell from '../components/templates/AppShell';
import Slot from '../extensions/Slot';
import { installNav } from '../input/nav';

/** A page an extension draws through `host.page`; it receives the path after `/web/extensions/<id>/`. */
export default function Extension(props: { id: string; path: string }) {
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell back>
            <Slot name={`page:${props.id}`} ctx={props.path} />
        </AppShell>
    );
}
