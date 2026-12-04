import { createResource } from 'solid-js';
import { api } from '../../../api';

type Culture = { Name: string; DisplayName: string; TwoLetterISOLanguageName: string };
type Country = { DisplayName: string; TwoLetterISORegionName: string };

/** Culture and country lists, fetched in one go once `on` is true; options are [value, label]. */
export function locales(on: () => boolean) {
    const [data] = createResource(
        () => on() || undefined,
        () => Promise.all([api<Culture[]>('/Localization/Cultures'), api<Country[]>('/Localization/Countries')]),
    );
    const cultures = () => (data.error ? [] : (data()?.[0] ?? []));
    const countries = () => (data.error ? [] : (data()?.[1] ?? []));
    return {
        error: () => data.error,
        ui: (): [string, string][] => cultures().map((c) => [c.Name, c.DisplayName]),
        language: (): [string, string][] => [...new Map(cultures().map((c) => [c.TwoLetterISOLanguageName, c.DisplayName])).entries()],
        country: (): [string, string][] => countries().map((c) => [c.TwoLetterISORegionName, c.DisplayName]),
    };
}
