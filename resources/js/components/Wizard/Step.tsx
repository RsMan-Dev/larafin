import { router } from 'inertia-adapter-solid';
import { type JSX, Show } from 'solid-js';
import banner from '../../../images/banner.png';
import { setApi } from '../../api';

const STEPS = ['start', 'user', 'library', 'settings', 'remoteaccess', 'finish'];
const SESSION = 'wizard-api';
export const input = 'rounded bg-raised px-3 py-2 outline-none focus:outline-2 focus:outline-accent';
export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The account made at the user step signs the later steps in: shared props carry no token before it exists. */
export function rememberApi(api: { token: string; user_id: string } | null) {
    if (api) sessionStorage.setItem(SESSION, JSON.stringify(api));
    else sessionStorage.removeItem(SESSION);
}

/** Pages reset the token when they open; steps after the user step take it back. */
export function restoreApi() {
    const saved = sessionStorage.getItem(SESSION);
    if (saved) setApi(JSON.parse(saved));
}

/** One wizard page: banner, title, body, and the back and next buttons. */
export default function Step(props: {
    step: string;
    title: string;
    error?: string;
    busy?: boolean;
    next: () => void;
    nextLabel?: string;
    children: JSX.Element;
}) {
    const at = STEPS.indexOf(props.step);
    return (
        <main class="page flex flex-col items-center justify-center space-y-6 px-4 py-10">
            <img src={banner} alt="larafin" class="h-7 w-auto" />
            <form
                class="grid w-full max-w-md gap-4"
                onSubmit={(e) => {
                    e.preventDefault();
                    props.next();
                }}
            >
                <h1 class="text-xl font-semibold">{props.title}</h1>
                <Show when={props.error}>
                    <p role="alert" class="rounded-xl bg-red-500/15 px-4 py-3 text-sm text-red-300">
                        {props.error}
                    </p>
                </Show>
                {props.children}
                <div class="flex justify-between">
                    <Show when={at > 1} fallback={<span />}>
                        <button type="button" class="focusable rounded bg-white/5 px-4 py-2 text-soft" data-nav onClick={() => router.visit(`/web/wizard/${STEPS[at - 1]}`)}>
                            Précédent
                        </button>
                    </Show>
                    <button type="submit" class="focusable rounded bg-accent px-4 py-2 font-medium text-white disabled:opacity-40" data-nav disabled={props.busy}>
                        {props.nextLabel ?? 'Suivant'}
                    </button>
                </div>
            </form>
        </main>
    );
}

export const goNext = (step: string) => router.visit(`/web/wizard/${STEPS[STEPS.indexOf(step) + 1]}`);
