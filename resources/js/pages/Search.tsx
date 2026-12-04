import { onCleanup, onMount } from 'solid-js';
import AppShell from '../components/AppShell';
import { installNav } from '../nav';

export default function Search(props: { q: string }) {
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell title="Recherche" back>
            <p class="text-muted">{props.q}</p>
        </AppShell>
    );
}
