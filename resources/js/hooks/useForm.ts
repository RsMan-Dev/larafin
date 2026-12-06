import { createSignal } from 'solid-js';
import { createStore, reconcile } from 'solid-js/store';
import { router, usePage } from '../lib/inertia';

/** A form posted as an Inertia visit: the server's validation errors come back in the page's `errors` prop. */
export function useForm<T extends Record<string, unknown>>(initial: T) {
    const [data, setData] = createStore<T>({ ...initial });
    const [errors, setErrors] = createStore<Partial<Record<keyof T, string>>>({});
    const [processing, setProcessing] = createSignal(false);
    return {
        data,
        errors,
        get processing() {
            return processing();
        },
        setData: <K extends keyof T & string>(key: K, value: T[K]) => (setData as (k: K, v: T[K]) => void)(key, value),
        async post(href: string) {
            setProcessing(true);
            await router.post(href, { ...data });
            setErrors(reconcile((usePage().props.errors ?? {}) as Partial<Record<keyof T, string>>));
            setProcessing(false);
        },
    };
}
