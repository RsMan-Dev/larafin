// Over HTTP, another site's frame (the webOS 6+ app) keeps no cookie: the page signs in with a
// Jellyfin token kept in its storage, as Jellyfin's web client does, and sends it on every request.
const crossSite = () => {
    try {
        return !window.top!.location.href;
    } catch {
        return true;
    }
};

export const tokenMode = location.protocol === 'http:' && window.top !== window && crossSite();

const KEY = 'larafin_token';
const LAST = 'larafin_last_page';

export const keptToken = (): string | null => (tokenMode ? localStorage.getItem(KEY) : null);

export const keepToken = (token: string | null) => (token ? localStorage.setItem(KEY, token) : localStorage.removeItem(KEY));

export const tokenHeader = (): Record<string, string> => {
    const token = keptToken();
    return token ? { Authorization: `MediaBrowser Token="${token}"` } : {};
};

/** A URL loaded without headers (a `<video>`, a book), with the token as Jellyfin's `ApiKey`. */
export const keyed = (url: string): string => {
    const token = keptToken();
    return token ? `${url}${url.includes('?') ? '&' : '?'}ApiKey=${encodeURIComponent(token)}` : url;
};

/** The page to come back to when a full load lands on the login page for want of a cookie. */
export const lastPage = (url?: string): string => (url ? (localStorage.setItem(LAST, url), url) : (localStorage.getItem(LAST) ?? '/web'));
