import { lazy, onCleanup, onMount, Show } from 'solid-js';
import { useSearchParams } from '../lib/inertia';
import AppShell from '../components/templates/AppShell';
import Feed from '../components/organisms/Home/Feed';
import { installNav } from '../input/nav';

const Favorites = lazy(() => import('../components/organisms/Home/Favorites'));

export default function Home() {
    onMount(() => onCleanup(installNav()));
    const params = useSearchParams();
    const favorites = () => params().get('tab') === 'favorites';

    return (
        <AppShell
            tabs={[
                { label: 'Accueil', href: '/web', icon: 'home', current: !favorites() },
                { label: 'Favoris', href: '/web?tab=favorites', icon: 'favorite', current: favorites() },
            ]}
        >
            <Show when={favorites()} fallback={<Feed />}>
                <Favorites />
            </Show>
        </AppShell>
    );
}

// Intent on a link to /web (the Favoris tab included) loads the other tab's chunk.
Home.preload = () => void Favorites.preload();
