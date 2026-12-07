import { createResource, For } from 'solid-js';
import Row from '../../molecules/Row';
import ProgramCard from '../../molecules/ProgramCard';
import { programs, refresh } from './data';
import type { Program } from './data';

/** A shelf of programmes for one set of guide filters. */
export function ProgramShelf(props: { title: string; query: Record<string, string | number | boolean> }) {
    const [items] = createResource(() => programs({ limit: 24, ...props.query }));
    return <Row title={props.title} items={items() ?? []} card={(p) => <ProgramCard program={p as Program} />} />;
}

/** The "Programmes" tab: what is on now, then what is coming, by kind. */
export default function Programs() {
    const now = new Date().toISOString();
    const ahead = { MinEndDate: now };
    void refresh();
    const sections: [string, Record<string, boolean | string>][] = [
        ['En ce moment', { IsAiring: true }],
        ['Programmes à venir', { MinStartDate: now }],
        ['Épisodes', { ...ahead, IsSeries: true }],
        ['Films', { ...ahead, IsMovie: true }],
        ['Sport', { ...ahead, IsSports: true }],
        ['Enfants', { ...ahead, IsKids: true }],
        ['Actualités', { ...ahead, IsNews: true }],
    ];
    return <For each={sections}>{([title, query]) => <ProgramShelf title={title} query={query} />}</For>;
}
