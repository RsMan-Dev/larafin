export type KeyActions = Record<string, () => void>;

export const keyHandler = (actions: () => KeyActions, wake: () => void) => (e: KeyboardEvent) => {
    wake();
    const action = actions()[e.key];
    // Inputs keep their own keys (volume slider); Space on a focused button clicks it.
    if (!action || e.target instanceof HTMLInputElement || (e.key === ' ' && e.target instanceof HTMLButtonElement)) return;
    e.preventDefault();
    action();
};
