import { createEffect, createSignal, For, onCleanup, Show } from 'solid-js';
import Icon from '../Icon';
import { FIELD } from '../ItemMenu/ui';
import type { ViewSettings, ViewTab } from './viewSettings';
import { imageTypeVisible } from './viewSettings';

const button = 'focusable grid h-9 w-9 shrink-0 place-items-center rounded-full text-soft hover:bg-white/10';
const panel = 'absolute right-0 top-full z-30 mt-1 w-64 rounded-lg bg-panel p-2 shadow-xl';
const option = 'focusable flex w-full items-center space-x-2 rounded px-3 py-2 text-left text-sm hover:bg-white/10';
const VIEW_MODES: [ViewSettings['ViewMode'], string][] = [
    ['grid', 'Vue grille'],
    ['list', 'Vue liste'],
];
const IMAGE_TYPES: [ViewSettings['ImageType'], string][] = [
    ['Primary', 'Principale (Affiche)'],
    ['Banner', 'Bannière'],
    ['Disc', 'Disque'],
    ['Logo', 'Logo'],
    ['Thumb', 'Vignette'],
];

/** Toolbar button opening the view settings of a library tab; each change is saved by the caller. */
export default function ViewSettingsButton(props: { tab: ViewTab; settings: ViewSettings; onChange: (next: ViewSettings) => void }) {
    const [open, setOpen] = createSignal(false);
    let root!: HTMLDivElement;
    const set = <K extends keyof ViewSettings>(key: K, value: ViewSettings[K]) => props.onChange({ ...props.settings, [key]: value });

    // Closing listeners exist only while the panel is open.
    createEffect(() => {
        if (!open()) return;
        const onDown = (e: MouseEvent) => {
            if (!root.contains(e.target as Node)) setOpen(false);
        };
        const onKey = (e: KeyboardEvent) => {
            if (e.key === 'Escape') setOpen(false);
        };
        document.addEventListener('mousedown', onDown);
        document.addEventListener('keydown', onKey);
        onCleanup(() => {
            document.removeEventListener('mousedown', onDown);
            document.removeEventListener('keydown', onKey);
        });
    });

    return (
        <div ref={root} class="relative">
            <button type="button" class={button} data-nav aria-label="Réglages de vue" aria-expanded={open()} onClick={() => setOpen(!open())}>
                <Icon name="tune" />
            </button>
            <Show when={open()}>
                <div class={panel}>
                    <For each={VIEW_MODES}>
                        {([mode, label]) => (
                            <button type="button" class={option} data-nav aria-pressed={props.settings.ViewMode === mode} onClick={() => set('ViewMode', mode)}>
                                <span class="flex-1">{label}</span>
                                <Show when={props.settings.ViewMode === mode}>
                                    <Icon name="check" />
                                </Show>
                            </button>
                        )}
                    </For>
                    <Show when={props.settings.ViewMode === 'grid'}>
                        <div class="mt-2 space-y-2 border-t border-white/10 px-3 pt-2 text-sm">
                            <Show when={imageTypeVisible(props.tab)}>
                                <label class="block">
                                    <span class="text-soft">Type d'image</span>
                                    <select class={FIELD} data-nav value={props.settings.ImageType} onChange={(e) => set('ImageType', e.currentTarget.value as ViewSettings['ImageType'])}>
                                        <For each={IMAGE_TYPES}>{([value, label]) => <option value={value}>{label}</option>}</For>
                                    </select>
                                </label>
                            </Show>
                            <Check label="Afficher le titre" checked={props.settings.ShowTitle} onChange={(v) => set('ShowTitle', v)} />
                            <Show when={imageTypeVisible(props.tab)}>
                                <Check label="Afficher l'année" checked={props.settings.ShowYear} onChange={(v) => set('ShowYear', v)} />
                            </Show>
                            <Check label="Mise en page en cartes" checked={props.settings.CardLayout} onChange={(v) => set('CardLayout', v)} />
                        </div>
                    </Show>
                </div>
            </Show>
        </div>
    );
}

function Check(props: { label: string; checked: boolean; onChange: (value: boolean) => void }) {
    return (
        <label class="flex items-center space-x-2">
            <input type="checkbox" data-nav checked={props.checked} onChange={(e) => props.onChange(e.currentTarget.checked)} />
            <span>{props.label}</span>
        </label>
    );
}
