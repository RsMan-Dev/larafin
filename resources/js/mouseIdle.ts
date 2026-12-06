/** Hides the pointer after 5 s without movement; never on mobile, where there is no pointer. */
export function watchMouseIdle(): () => void {
    let timer = 0;
    const wake = () => {
        document.body.classList.remove('mouse-idle', 'mouse-idle-tv');
        clearTimeout(timer);
        timer = window.setTimeout(() => {
            const layout = document.documentElement.dataset.layout;
            if (layout === 'mobile') return;
            document.body.classList.add('mouse-idle');
            if (layout === 'tv') document.body.classList.add('mouse-idle-tv');
        }, 5000);
    };
    window.addEventListener('pointermove', wake, { passive: true });
    window.addEventListener('mousemove', wake, { passive: true });
    wake();
    return () => {
        clearTimeout(timer);
        window.removeEventListener('pointermove', wake);
        window.removeEventListener('mousemove', wake);
        document.body.classList.remove('mouse-idle', 'mouse-idle-tv');
    };
}

