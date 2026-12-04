import { onCleanup, onMount } from 'solid-js';
import AppShell from '../components/AppShell';
import { installNav } from '../nav';

export default function Item(props: { id: string }) {
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell title="Élément" back>
            <p class="text-muted">{props.id}</p>
        </AppShell>
    );
}
