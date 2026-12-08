import { lazy, onCleanup, onMount } from 'solid-js';
import { useSearchParams } from '../lib/inertia';
import AppShell from '../components/templates/AppShell';
import Feed, { type FeedSent } from '../components/organisms/Home/Feed';
import { installNav } from '../input/nav';
import { t } from '../lib/i18n';

const Favorites = lazy(() => import('../components/organisms/Home/Favorites'));

export default function Home(props: { sent?: FeedSent }) {
    onMount(() => onCleanup(installNav()));
    const params = useSearchParams();
    const favorites = () => params().get('tab') === 'favorites';

    return (
        <AppShell
            tabs={[
                { label: t('app.shell.home'), href: '/web', icon: 'home', current: !favorites() },
                { label: t('app.shell.favorites'), href: '/web?tab=favorites', icon: 'favorite', current: favorites() },
            ]}
        >
            {favorites() ? (
                <Favorites />
            ) : (
                <Feed sent={props.sent} />
            )}
        </AppShell>
    );
}

// Intent on a link to /web (the Favoris tab included) loads the other tab's chunk.
Home.preload = () => void Favorites.preload();
