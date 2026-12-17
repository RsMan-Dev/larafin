import { lazy } from 'solid-js';
import { useSearchParams } from '../lib/inertia';
import AppShell from '../components/templates/AppShell';
import Feed, { type FeedSent } from '../components/organisms/Home/Feed';
import { t } from '../lib/i18n';

const Favorites = lazy(() => import('../components/organisms/Home/Favorites'));
const Lists = lazy(() => import('../components/organisms/Home/Lists'));

export default function Home(props: { sent?: FeedSent }) {
    const params = useSearchParams();
    const tab = () => params().get('tab');

    return (
        <AppShell
            tabs={[
                { label: t('app.shell.home'), href: '/web', icon: 'home', current: !tab() },
                { label: t('app.shell.favorites'), href: '/web?tab=favorites', icon: 'favorite', current: tab() === 'favorites' },
                { label: t('app.shell.lists'), href: '/web?tab=lists', icon: 'playlist_play', current: tab() === 'lists' },
            ]}
        >
            {tab() === 'favorites' ? <Favorites /> : tab() === 'lists' ? <Lists /> : <Feed sent={props.sent} />}
        </AppShell>
    );
}

// Intent on a link to /web (the Favoris and Listes tabs included) loads the other tabs' chunks.
Home.preload = () => void (Favorites.preload(), Lists.preload());
