import { createComponent } from 'solid-js';
import { render } from 'solid-js/web';
import { isItem } from '../../../lib/items';
import type { Entry } from '../../../lib/items';
import type { EditorProps } from './Dialog';

export type EditorKind = 'metadata' | 'images' | 'identify' | 'subtitles' | 'lyrics' | 'merge';

const loaders: Record<EditorKind, () => Promise<{ default: (p: EditorProps) => import('solid-js').JSX.Element }>> = {
    metadata: () => import('./Metadata'),
    images: () => import('./Images'),
    identify: () => import('./Identify'),
    subtitles: () => import('./Subtitles'),
    lyrics: () => import('./Lyrics'),
    merge: () => import('./Merge'),
};

/** Opens an admin item editor; resolves when it closes, true if the item changed. */
export async function openEditor(kind: EditorKind, item: Entry): Promise<boolean> {
    // Only library items have editors: folders, people, channels and programmes are not edited here.
    if (!isItem(item)) return false;
    const editor = (await loaders[kind]()).default;
    return new Promise((resolve) => {
        const host = document.createElement('div');
        document.body.appendChild(host);
        let changed = false;
        const dispose = render(
            () =>
                createComponent(editor, {
                    item,
                    onChange: () => (changed = true),
                    onClose: () => {
                        dispose();
                        host.remove();
                        resolve(changed);
                    },
                }),
            host,
        );
    });
}
