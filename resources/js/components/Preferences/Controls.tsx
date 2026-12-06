import { FieldsForm } from './fields';

/** Gamepad and scrolling, kept on this device only. */
export default function Controls() {
    return (
        <FieldsForm
            fields={[
                { key: 'enableGamepad', where: 'local', type: 'check', heading: 'Contrôles', label: 'Activer la manette de jeu', def: true },
                { key: 'enableSmoothScroll', where: 'local', type: 'check', label: 'Défilement fluide', help: 'Peut ralentir les appareils modestes.' },
            ]}
        />
    );
}
