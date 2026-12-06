import { For, createResource, createSignal } from 'solid-js';
import { api } from '../../lib/api';
import AdminLayout from '../../components/templates/AdminLayout';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import { SEVERITY_ICON, relative } from '../../components/organisms/Admin/shared';
import type { ActivityEntry, Paged } from '../../components/organisms/Admin/shared';
import Icon from '../../components/atoms/Icon';

const PAGE = 50;
const FILTERS = [
    ['Tout', undefined],
    ['Utilisateurs', true],
    ['Système', false],
] as const;

export default function Activity() {
    const [filter, setFilter] = createSignal(0);
    const [start, setStart] = createSignal(0);
    const [log] = createResource(
        () => ({ start: start(), hasUserId: FILTERS[filter()][1] }),
        (q) =>
            api<Paged<ActivityEntry>>('/System/ActivityLog/Entries', {
                query: { startIndex: q.start, limit: PAGE, hasUserId: q.hasUserId },
            }),
    );
    const total = () => log()?.TotalRecordCount ?? 0;
    const pick = (i: number) => {
        setFilter(i);
        setStart(0);
    };

    return (
        <AdminLayout section="activity" title="Activité">
            <div class="flex flex-wrap items-center justify-between">
                <div class="mr-4 mb-4 flex space-x-2">
                    <For each={FILTERS}>
                        {([label], i) => (
                            <button
                                type="button"
                                class="nav-link"
                                data-nav
                                aria-pressed={filter() === i()}
                                onClick={() => pick(i())}
                            >
                                {label}
                            </button>
                        )}
                    </For>
                </div>
                <div class="mb-4 flex items-center space-x-4 text-sm text-muted">
                    <span>
                        {total() ? start() + 1 : 0}-{Math.min(start() + PAGE, total())} sur {total()}
                    </span>
                    <button
                        type="button"
                        class="icon"
                        data-nav
                        aria-label="Page précédente"
                        disabled={start() === 0}
                        onClick={() => setStart(Math.max(0, start() - PAGE))}
                    >
                        <Icon name="chevron_left" />
                    </button>
                    <button
                        type="button"
                        class="icon"
                        data-nav
                        aria-label="Page suivante"
                        disabled={start() + PAGE >= total()}
                        onClick={() => setStart(start() + PAGE)}
                    >
                        <Icon name="chevron_right" />
                    </button>
                </div>
            </div>
            <Alert text={log.error && message(log.error)} />
            <div class="surface overflow-x-auto">
                <table class="w-full text-left text-sm">
                    <thead class="text-muted">
                        <tr class="border-b border-line">
                            <th class="px-4 py-3 font-medium">Heure</th>
                            <th class="px-4 py-3 font-medium">Niveau</th>
                            <th class="px-4 py-3 font-medium">Utilisateur</th>
                            <th class="px-4 py-3 font-medium">Nom</th>
                            <th class="px-4 py-3 font-medium">Synopsis</th>
                        </tr>
                    </thead>
                    <tbody>
                        <For each={log()?.Items}>
                            {(e) => (
                                <tr class="border-b border-line">
                                    <td class="px-4 py-3 whitespace-nowrap">
                                        <time datetime={e.Date}>{relative(e.Date)}</time>
                                    </td>
                                    <td class="px-4 py-3 text-accent">
                                        <Icon name={SEVERITY_ICON[e.Severity] ?? 'notifications'} size={20} />
                                        <span class="sr-only">{e.Severity}</span>
                                    </td>
                                    <td class="px-4 py-3">
                                        <Icon name={e.UserId ? 'person' : 'dns'} size={20} class="text-muted" />
                                        <span class="sr-only">{e.UserId ? 'Utilisateur' : 'Système'}</span>
                                    </td>
                                    <td class="px-4 py-3">{e.Name}</td>
                                    <td class="px-4 py-3 text-muted">{e.ShortOverview}</td>
                                </tr>
                            )}
                        </For>
                    </tbody>
                </table>
            </div>
        </AdminLayout>
    );
}
