import { makeEventListener } from '@solid-primitives/event-listener';
import { createEffect, createSignal, For } from 'solid-js';
import Icon from '../../atoms/Icon';
import CheckField from '../../molecules/CheckField';
import SelectField from '../../molecules/SelectField';
import type { ViewSettings, ViewTab } from './viewSettings';
import { imageTypeVisible } from './viewSettings';
import { t } from '../../../lib/i18n';

const VIEW_MODES: [ViewSettings['ViewMode'], string][] = [
    ['grid', 'library.view.grid'],
    ['list', 'library.view.list'],
];
const IMAGE_TYPES: [ViewSettings['ImageType'], string][] = [
    ['Primary', 'library.view.image.primary'],
    ['Banner', 'library.view.image.banner'],
    ['Disc', 'library.view.image.disc'],
    ['Logo', 'library.view.image.logo'],
    ['Thumb', 'library.view.image.thumb'],
];

/** Toolbar button opening the view settings of a library tab; each change is saved by the caller. */
export default function ViewSettingsButton(props: { tab: ViewTab; settings: ViewSettings; onChange: (next: ViewSettings) => void }) {
    const [open, setOpen] = createSignal(false);
    let root!: HTMLDivElement;
    const set = <K extends keyof ViewSettings>(key: K, value: ViewSettings[K]) => props.onChange({ ...props.settings, [key]: value });

    // Closing listeners exist only while the panel is open.
    createEffect(() => {
        if (!open()) return;
        makeEventListener(document, 'mousedown', (e: MouseEvent) => {
            if (!root.contains(e.target as Node)) setOpen(false);
        });
        makeEventListener(document, 'keydown', (e: KeyboardEvent) => {
            if (e.key === 'Escape') setOpen(false);
        });
    });

    return (
        <div ref={root} class="relative">
            <button type="button" class="icon h-9 w-9" data-nav aria-label={t('library.view.settings')} aria-expanded={open()} onClick={() => setOpen(!open())}>
                <Icon name="tune" />
            </button>
            {open() && (
                <div class="popover absolute right-0 top-full z-30 mt-1 w-64">
                    <For each={VIEW_MODES}>
                        {([mode, label]) => (
                            <button type="button" class="menu-item" data-nav aria-pressed={props.settings.ViewMode === mode} onClick={() => set('ViewMode', mode)}>
                                <span class="flex-1">{t(label)}</span>
                                {props.settings.ViewMode === mode && <Icon name="check" />}
                            </button>
                        )}
                    </For>
                    {props.settings.ViewMode === 'grid' && (
                        <div class="mt-2 space-y-2 border-t border-white/10 px-3 pt-2 text-sm">
                            {imageTypeVisible(props.tab) && (
                                <SelectField label={t('library.view.imageType')} value={props.settings.ImageType} options={IMAGE_TYPES.map(([v, l]): [string, string] => [v, t(l)])} onChange={(v) => set('ImageType', v as ViewSettings['ImageType'])} />
                            )}
                            <CheckField label={t('library.view.showTitle')} checked={props.settings.ShowTitle} onChange={(v) => set('ShowTitle', v)} />
                            {imageTypeVisible(props.tab) && (
                                <CheckField label={t('library.view.showYear')} checked={props.settings.ShowYear} onChange={(v) => set('ShowYear', v)} />
                            )}
                            <CheckField label={t('library.view.cardLayout')} checked={props.settings.CardLayout} onChange={(v) => set('CardLayout', v)} />
                        </div>
                    )}
                </div>
            )}
        </div>
    );
}
