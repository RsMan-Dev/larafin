import { createResource } from 'solid-js';
import { createStore } from 'solid-js/store';
import { Form, Heading, Loaded, Select, loadDisplay, saveDisplay } from './common';
import type { DisplayPrefs } from './common';

const LANGUAGE: [string, string][] = [
    ['', 'Auto'],
    ['fr', 'Français'],
    ['en-US', 'English'],
];
const THEME: [string, string][] = [
    ['', 'Auto'],
    ['dark', 'Sombre'],
    ['light', 'Clair'],
];
const SCREENSAVER: [string, string][] = [
    ['none', 'Aucun'],
    ['backdrop', 'Image de fond'],
    ['logo', 'Logo'],
];

/** Language, theme and screensaver, stored as the display preferences' custom values. */
export default function Display() {
    const [res] = createResource(loadDisplay);
    return <Loaded res={res}>{(prefs) => <DisplayForm prefs={prefs} />}</Loaded>;
}

function DisplayForm(props: { prefs: DisplayPrefs }) {
    const [prefs, setPrefs] = createStore<DisplayPrefs>({ ...props.prefs, CustomPrefs: { ...props.prefs.CustomPrefs } });
    return (
        <Form onSave={() => saveDisplay({ ...prefs })}>
            <Heading>Localisation</Heading>
            <Select
                label="Langue d'affichage"
                value={prefs.CustomPrefs.language ?? ''}
                options={LANGUAGE}
                onChange={(v) => setPrefs('CustomPrefs', 'language', v)}
            />
            <Heading>Affichage</Heading>
            <Select
                label="Thème"
                value={prefs.CustomPrefs.appTheme ?? ''}
                options={THEME}
                onChange={(v) => setPrefs('CustomPrefs', 'appTheme', v)}
            />
            <Select
                label="Écran de veille"
                value={prefs.CustomPrefs.screensaver ?? 'none'}
                options={SCREENSAVER}
                onChange={(v) => setPrefs('CustomPrefs', 'screensaver', v)}
            />
        </Form>
    );
}
