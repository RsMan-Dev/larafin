export type Card = {
    id: string;
    name: string;
    kind: string;
    year: number | null;
    subtitle: string | null;
    image: string | null;
    progress: number | null;
    played: boolean;
};

export type Library = { id: string; name: string; kind: string };

export type Item = {
    id: string;
    kind: string;
    name: string;
    original_title: string | null;
    overview: string | null;
    tagline: string | null;
    year: number | null;
    runtime_seconds: number | null;
    community_rating: number | null;
    official_rating: string | null;
    index_number: number | null;
    parent_index_number: number | null;
    series_id: string | null;
};

export type Person = { name: string; role: string | null; kind: string; image: string | null };

export type HomeProps = {
    is_admin: boolean;
    libraries: Library[];
    resume: Card[];
    next_up: Card[];
    latest: { library: Library; items: Card[] }[];
};
export type LibraryProps = { library: Library; items: Card[] };
export type ItemProps = {
    item: Item;
    poster: Card | null;
    backdrop: string | null;
    genres: string[];
    people: Person[];
    children: Card[];
    play: string | null;
};
export type PlayerProps = { item: Item; stream: string; position_seconds: number; next: string | null };
export type SearchProps = { q: string; results: Card[] };
export type AdminUser = {
    id: string;
    name: string;
    is_admin: boolean;
    is_disabled: boolean;
    last_login_at: string | null;
};
export type AdminProps = {
    users: AdminUser[];
    libraries: Library[];
    status: string | null;
    errors?: Record<string, string>;
};
