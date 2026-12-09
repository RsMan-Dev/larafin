import { t } from '../../lib/i18n';
import { For, createSignal } from 'solid-js';

/** An editable list of strings: one chip each, removed on click, and an input to add more. */
export default function TagInput(props: { label: string; values: string[]; onChange: (values: string[]) => void }) {
    const [text, setText] = createSignal('');
    const add = () => {
        const tag = text().trim();
        if (tag && !props.values.includes(tag)) props.onChange([...props.values, tag]);
        setText('');
    };
    return (
        <fieldset class="stack text-sm text-soft">
            <legend>{props.label}</legend>
            {props.values.length > 0 && (
                <div class="wrap">
                    <For each={props.values}>
                        {(tag) => (
                            <button type="button" class="chip focusable" data-nav aria-label={t('common.removeNamed', { name: tag })} onClick={() => props.onChange(props.values.filter((v) => v !== tag))}>
                                {tag} ✕
                            </button>
                        )}
                    </For>
                </div>
            )}
            <div class="flex space-x-2">
                <input
                    class="min-w-0 flex-1"
                    aria-label={props.label}
                    data-nav
                    value={text()}
                    onInput={(e) => setText(e.currentTarget.value)}
                    onKeyDown={(e) => e.key === 'Enter' && (e.preventDefault(), add())}
                />
                <button type="button" data-nav onClick={add}>
                    {t('common.add')}
                </button>
            </div>
        </fieldset>
    );
}
