import { createResource } from 'solid-js';
import { Localization_countries, Localization_cultures, Localization_options } from '../../../api/apis/Localization';

/** UI languages (jellyfin-web's /Localization/Options), cultures and countries, fetched in one go once `on` is true; options are [value, label]. */
export function locales(on: () => boolean) {
    const [data] = createResource(
        () => on() || undefined,
        () =>
            Promise.all([
                Localization_cultures(),
                Localization_countries(),
                Localization_options(),
            ]),
    );
    return {
        error: () => data.error,
        ui: (): [string, string][] => (data.error ? [] : (data()?.[2] ?? [])).map((o) => [o.Value, o.Name]),
        language: (): [string, string][] => [
            ...new Map((data.error ? [] : (data()?.[0] ?? [])).map((c) => [c.TwoLetterISOLanguageName, c.DisplayName])).entries(),
        ],
        country: (): [string, string][] => (data.error ? [] : (data()?.[1] ?? [])).map((c) => [c.TwoLetterISORegionName, c.DisplayName]),
    };
}
