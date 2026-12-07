export type SharedProps = {
    name: string;
    status: string | null;
    is_admin: boolean;
    api: { token: string; user_id: string } | null;
    theme: 'jellyfin' | 'elegantfin';
    extensions: { id: string; module: string | null; style: string | null }[];
};

export type CardShape = 'portrait' | 'backdrop' | 'square';
