import type { CardShape } from '../types';
import type { Entry } from './items';

/** tall: a poster's height for the row; wide: a backdrop's. Every card of a row shares that height. */
export type Family = 'tall' | 'wide';

export const PREFERRED_FAMILY: Record<string, Family> = {
    Movie: 'tall', Series: 'tall', Season: 'tall', BoxSet: 'tall', Book: 'tall', AudioBook: 'tall', Person: 'tall',
    CollectionFolder: 'tall', UserView: 'tall', Folder: 'tall',
    Episode: 'wide', Video: 'wide', MusicVideo: 'wide', Trailer: 'wide', TvChannel: 'wide', Program: 'wide', Photo: 'wide',
    PhotoAlbum: 'wide', Audio: 'wide', MusicAlbum: 'wide', MusicArtist: 'wide', Playlist: 'wide', Genre: 'wide', MusicGenre: 'wide',
};

const DEFAULT: Record<Family, CardShape> = { tall: 'portrait', wide: 'backdrop' };

export const SHAPES: Record<string, Record<Family, CardShape>> = {
    Movie: { tall: 'portrait', wide: 'backdrop' },
    Series: { tall: 'portrait', wide: 'backdrop' },
    BoxSet: { tall: 'portrait', wide: 'backdrop' },
    Season: { tall: 'portrait', wide: 'backdrop' },
    Episode: { tall: 'portrait', wide: 'backdrop' },
    Person: { tall: 'portrait', wide: 'square' },
    Audio: { tall: 'square', wide: 'square' },
    MusicAlbum: { tall: 'square', wide: 'square' },
    MusicArtist: { tall: 'square', wide: 'square' },
    MusicGenre: { tall: 'square', wide: 'square' },
    Book: { tall: 'portrait', wide: 'square' },
    AudioBook: { tall: 'portrait', wide: 'square' },
    Video: { tall: 'backdrop', wide: 'backdrop' },
    MusicVideo: { tall: 'backdrop', wide: 'backdrop' },
    Trailer: { tall: 'backdrop', wide: 'backdrop' },
    TvChannel: { tall: 'backdrop', wide: 'backdrop' },
    Program: { tall: 'backdrop', wide: 'backdrop' },
    Photo: { tall: 'square', wide: 'backdrop' },
    PhotoAlbum: { tall: 'square', wide: 'backdrop' },
    CollectionFolder: { tall: 'portrait', wide: 'backdrop' },
    UserView: { tall: 'portrait', wide: 'backdrop' },
    Folder: { tall: 'portrait', wide: 'backdrop' },
};

/** The family most of the items prefer; a tie or no item gives tall. */
export function familyOf(items: Entry[]): Family {
    const wide = items.filter((item) => PREFERRED_FAMILY[item.Type] === 'wide').length;
    return wide * 2 > items.length ? 'wide' : 'tall';
}

/** The card shape of an item in a family; an audio playlist is a music list. */
export function shapeOf(item: Entry, family: Family): CardShape {
    const kind = item.Type === 'Playlist' && item.MediaType === 'Audio' ? 'Audio' : item.Type;
    return (SHAPES[kind] ?? DEFAULT)[family];
}
