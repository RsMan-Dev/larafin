import { Link } from 'inertia-adapter-solid';
import banner from '../../images/banner.png';

interface Props {
    error: { status: number; message: string };
}

export default function Error(props: Props) {
    return (
        <main class="page flex flex-col items-center justify-center space-y-6 px-4 text-center">
            <img src={banner} alt="larafin" class="h-7 w-auto" />
            <p class="text-7xl font-black tracking-tighter text-accent">{props.error.status}</p>
            <p class="text-soft">{props.error.message}</p>
            <Link href="/web" class="btn primary">
                Retour à l'accueil
            </Link>
        </main>
    );
}
