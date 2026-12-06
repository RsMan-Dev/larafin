import { createResource } from 'solid-js';
import { api } from '../../../lib/api';

type Culture = { Name: string; DisplayName: string; TwoLetterISOLanguageName: string };
type Country = { DisplayName: string; TwoLetterISORegionName: string };
type Option = { Name: string; Value: string };

/** UI languages (jellyfin-web's /Localization/Options), cultures and countries, fetched in one go once `on` is true; options are [value, label]. */
export function locales(on: () => boolean) {
    const [data] = createResource(
        () => on() || undefined,
        () =>
            Promise.all([
                api<Culture[]>('/Localization/Cultures'),
                api<Country[]>('/Localization/Countries'),
                api<Option[]>('/Localization/Options'),
            ]),
    );
    const cultures = () => (data.error ? [] : (data()?.[0] ?? []));
    const countries = () => (data.error ? [] : (data()?.[1] ?? []));
    return {
        error: () => data.error,
        ui: (): [string, string][] => (data.error ? [] : (data()?.[2] ?? [])).map((o) => [o.Value, o.Name]),
        language: (): [string, string][] => [
            ...new Map(cultures().map((c) => [c.TwoLetterISOLanguageName, c.DisplayName])).entries(),
        ],
        country: (): [string, string][] => countries().map((c) => [c.TwoLetterISORegionName, c.DisplayName]),
    };
}
