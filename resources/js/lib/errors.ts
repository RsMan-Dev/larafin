import { t } from './i18n';
/** The text to show for a failed request; a 403 gets an explanation. */
export const message = (e: unknown) =>
    e instanceof Error && e.message.startsWith('403')
        ? t('app.errors.forbidden')
        : e instanceof Error
          ? e.message
          : String(e);
