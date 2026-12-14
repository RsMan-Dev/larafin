/** The element that scrolls the page (AppShell's content), or the window on pages without a shell. */
export const scroller = (): HTMLElement | Window => document.querySelector<HTMLElement>('[data-scroller]') ?? window;
