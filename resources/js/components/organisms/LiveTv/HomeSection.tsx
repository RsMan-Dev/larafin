import { Link } from 'inertia-adapter-solid';
import Icon from '../../atoms/Icon';
import { ProgramShelf } from './Programs';

/** The home page's Live TV section: shortcuts to the guide, the recordings and the schedule, then what is on now. */
export default function HomeSection() {
    return (
        <>
            <div class="mt-4 flex flex-wrap space-x-2">
                <Link href="/web/livetv/programs" class="btn" data-nav><Icon name="live_tv" size={18} />Programmes</Link>
                <Link href="/web/livetv/guide" class="btn" data-nav><Icon name="grid_view" size={18} />Guide</Link>
                <Link href="/web/livetv/recordings" class="btn" data-nav><Icon name="video_library" size={18} />Enregistrements</Link>
                <Link href="/web/livetv/schedule" class="btn" data-nav><Icon name="schedule" size={18} />Planning</Link>
            </div>
            <ProgramShelf title="En ce moment" query={{ IsAiring: true }} />
        </>
    );
}
