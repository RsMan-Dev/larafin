export type SharedProps = {
    name: string;
    status: string | null;
    is_admin: boolean;
    api: { token: string; user_id: string } | null;
    theme: 'jellyfin' | 'elegantfin';
    extensions: { id: string; module: string | null; style: string | null; texts: string[]; strings: Record<string, unknown>; slots: string[]; settings: Record<string, unknown> }[];
};

export type CardShape = 'portrait' | 'backdrop' | 'square' | 'banner';
