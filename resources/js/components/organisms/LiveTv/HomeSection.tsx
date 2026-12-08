import { Link } from '../../../lib/inertia';
import Icon from '../../atoms/Icon';
import { ProgramShelf } from './Programs';
import { t } from '../../../lib/i18n';

/** The home page's Live TV section: shortcuts to the guide, the recordings and the schedule, then what is on now. */
export default function HomeSection() {
    return (
        <>
            <div class="mt-4 flex flex-wrap space-x-2">
                <Link href="/web/livetv/programs" class="btn" data-nav><Icon name="live_tv" size={18} />{t('library.livetv.programs')}</Link>
                <Link href="/web/livetv/guide" class="btn" data-nav><Icon name="grid_view" size={18} />{t('library.livetv.guide')}</Link>
                <Link href="/web/livetv/recordings" class="btn" data-nav><Icon name="video_library" size={18} />{t('library.livetv.recordings')}</Link>
                <Link href="/web/livetv/schedule" class="btn" data-nav><Icon name="schedule" size={18} />{t('library.livetv.schedule')}</Link>
            </div>
            <ProgramShelf title={t('library.livetv.airing')} query={{ IsAiring: true }} />
        </>
    );
}
