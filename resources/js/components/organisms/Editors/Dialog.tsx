import type { Item } from '../../../api/types.gen';

export type EditorProps = { item: Item; onChange: () => void; onClose: () => void };
