import { createResource, For } from 'solid-js';
import { createStore } from 'solid-js/store';
import { api, userId } from '../../api';
import type { BaseItem, ItemsResult } from '../../types';
import { Check, Form, Heading, Loaded, Select, loadDisplay, loadUser, saveDisplay, saveUser } from './common';
import type { DisplayPrefs, UserDto } from './common';

const SECTIONS: [string, string][] = [
    ['smallLibraryTiles', 'Mes médias'],
    ['resume', 'Continuer de regarder'],
    ['resumeaudio', "Reprendre l'écoute"],
    ['resumebook', 'Reprendre la lecture'],
    ['livetv', 'TV en direct'],
    ['nextup', 'À suivre'],
    ['latestmedia', 'Médias récemment ajoutés'],
    ['none', 'Aucun'],
];
const DEFAULTS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'livetv', 'nextup', 'latestmedia', 'none', 'none', 'none', 'none'];

/** Loads the user, the display preferences and the media views together. */
const load = () =>
    Promise.all([loadUser(), loadDisplay(), api<ItemsResult>('/UserViews', { query: { userId: userId() } })]);

export default function HomeSections() {
    const [res] = createResource(load);
    return <Loaded res={res}>{([user, prefs, views]) => <HomeForm user={user} prefs={prefs} views={views.Items} />}</Loaded>;
}

function HomeForm(props: { user: UserDto; prefs: DisplayPrefs; views: BaseItem[] }) {
    const [cfg, setCfg] = createStore({ ...props.user.Configuration });
    const [prefs, setPrefs] = createStore<DisplayPrefs>({ ...props.prefs, CustomPrefs: { ...props.prefs.CustomPrefs } });
    const toggle = (id: string, hidden: boolean) =>
        setCfg('MyMediaExcludes', (list) => (hidden ? [...list, id] : list.filter((v) => v !== id)));
    return (
        <Form onSave={() => Promise.all([saveUser({ ...cfg }), saveDisplay({ ...prefs })])}>
            <Check
                label="Masquer le contenu déjà vu dans 'Ajouts récents'"
                checked={cfg.HidePlayedInLatest}
                onChange={(v) => setCfg('HidePlayedInLatest', v)}
            />
            <For each={DEFAULTS.slice(0, 10)}>
                {(fallback, i) => (
                    <Select
                        label={`Section ${i() + 1} de l'accueil`}
                        value={prefs.CustomPrefs[`homesection${i()}`] ?? fallback}
                        options={SECTIONS}
                        onChange={(v) => setPrefs('CustomPrefs', `homesection${i()}`, v)}
                    />
                )}
            </For>
            <Heading>Médias à masquer</Heading>
            <For each={props.views}>
                {(view) => (
                    <Check
                        label={view.Name}
                        checked={cfg.MyMediaExcludes.includes(view.Id)}
                        onChange={(v) => toggle(view.Id, v)}
                    />
                )}
            </For>
        </Form>
    );
}
