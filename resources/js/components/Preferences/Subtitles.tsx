import { createResource } from 'solid-js';
import { createStore } from 'solid-js/store';
import { Form, Heading, LANGUAGES, Loaded, Select, loadUser, saveUser } from './common';
import type { UserDto } from './common';

const MODES: [string, string][] = [
    ['Default', 'Par défaut'],
    ['Always', 'Toujours'],
    ['OnlyForced', 'Forcés uniquement'],
    ['None', 'Aucun'],
    ['Smart', 'Intelligent'],
];

/** Subtitle language and mode, saved in the user's configuration. */
export default function Subtitles() {
    const [res] = createResource(loadUser);
    return <Loaded res={res}>{(user) => <SubtitlesForm user={user} />}</Loaded>;
}

function SubtitlesForm(props: { user: UserDto }) {
    const [cfg, setCfg] = createStore({ ...props.user.Configuration });
    return (
        <Form onSave={() => saveUser({ ...cfg })}>
            <Heading>Sous-titres</Heading>
            <Select
                label="Langue de sous-titrage préférée"
                value={cfg.SubtitleLanguagePreference}
                options={LANGUAGES}
                onChange={(v) => setCfg('SubtitleLanguagePreference', v)}
            />
            <Select
                label="Mode des sous-titres"
                value={cfg.SubtitleMode}
                options={MODES}
                help="Les sous-titres seront chargés selon les marqueurs par défaut et forcé dans les métadonnées intégrées. Les langues préférées seront utilisées quand plusieurs options sont disponibles."
                onChange={(v) => setCfg('SubtitleMode', v)}
            />
        </Form>
    );
}
