// Browser-local settings, kept per user: the entry reads them (theme, layout) without loading the API client.
let user = '';

/** The user whose settings apply: the page being shown sets it before it mounts. */
export const setPrefsUser = (id: string | undefined) => {
    user = id ?? '';
};

export const localKey = (key: string) => `larafin-${user}-${key}`;

/** A browser-local setting (the part of the reference that never leaves the device), as a string. */
export const localPref = (key: string, def = ''): string => localStorage.getItem(localKey(key)) ?? def;
