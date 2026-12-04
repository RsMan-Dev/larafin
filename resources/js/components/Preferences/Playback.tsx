import { createResource } from 'solid-js';
import { createStore } from 'solid-js/store';
import { Check, Form, Heading, LANGUAGES, Loaded, Select, loadUser, saveUser } from './common';
import type { UserDto } from './common';

/** Audio and playback choices, saved in the user's configuration. */
export default function Playback() {
    const [res] = createResource(loadUser);
    return <Loaded res={res}>{(user) => <PlaybackForm user={user} />}</Loaded>;
}

function PlaybackForm(props: { user: UserDto }) {
    const [cfg, setCfg] = createStore({ ...props.user.Configuration });
    return (
        <Form onSave={() => saveUser({ ...cfg })}>
            <Heading>Réglages audio</Heading>
            <Select
                label="Langue audio préférée"
                value={cfg.AudioLanguagePreference ?? ''}
                options={LANGUAGES}
                onChange={(v) => setCfg('AudioLanguagePreference', v)}
            />
            <Check
                label="Utiliser le flux audio par défaut quelle que soit la langue"
                checked={cfg.PlayDefaultAudioTrack}
                onChange={(v) => setCfg('PlayDefaultAudioTrack', v)}
            />
            <Check
                label="Lire automatiquement l'épisode suivant"
                checked={cfg.EnableNextEpisodeAutoPlay}
                onChange={(v) => setCfg('EnableNextEpisodeAutoPlay', v)}
            />
        </Form>
    );
}
