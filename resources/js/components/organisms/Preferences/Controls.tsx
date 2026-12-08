import { t } from '../../../lib/i18n';
import { FieldsForm } from './fields';

/** Gamepad and scrolling, kept on this device only. */
export default function Controls() {
    return (
        <FieldsForm
            fields={[
                { key: 'enableGamepad', where: 'local', type: 'check', heading: t('prefs.controls.heading'), label: t('prefs.controls.gamepad'), def: true },
                { key: 'enableSmoothScroll', where: 'local', type: 'check', label: t('prefs.controls.smoothScroll'), help: t('prefs.controls.smoothScrollHelp') },
            ]}
        />
    );
}
