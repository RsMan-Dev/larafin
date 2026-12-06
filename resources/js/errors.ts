/** The text to show for a failed request; a 403 gets an explanation. */
export const message = (e: unknown) =>
    e instanceof Error && e.message.startsWith('403')
        ? 'Action refusée (403) : dernier administrateur ou droits insuffisants.'
        : e instanceof Error
          ? e.message
          : String(e);
