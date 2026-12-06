import { usePage } from 'inertia-adapter-solid';
import { Show, createResource, createSignal } from 'solid-js';
import { api, userId } from '../../api';
import type { SharedProps } from '../../types';
import Icon from '../Icon';
import { Alert, Form, Heading, Loaded, forgetUser, loadUser } from './common';
import type { UserDto } from './common';

const input = 'focusable rounded-lg bg-raised px-3 py-2.5 text-base text-[#e6e9ef]';

/** Avatar and password, the two forms of the profile. */
export default function Profile() {
    const page = usePage<SharedProps>();
    const [res] = createResource(loadUser);
    return (
        <Loaded res={res}>
            {(user) => <ProfileForms user={user} token={page.props.api?.token ?? ''} />}
        </Loaded>
    );
}

function ProfileForms(props: { user: UserDto; token: string }) {
    return (
        <>
            <Avatar tag={props.user.PrimaryImageTag} token={props.token} />
            <Password />
        </>
    );
}

function Avatar(props: { tag?: string; token: string }) {
    const [tag, setTag] = createSignal(props.tag);
    const [file, setFile] = createSignal<File>();
    const [error, setError] = createSignal('');
    const headers = (type?: string): Record<string, string> => ({
        Authorization: `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1", Token="${props.token}"`,
        ...(type ? { 'Content-Type': type } : {}),
    });
    const upload = async () => {
        const picked = file();
        if (!picked) return;
        const base64 = await new Promise<string>((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(String(reader.result).split(',')[1]);
            reader.onerror = () => reject(reader.error);
            reader.readAsDataURL(picked);
        });
        const res = await fetch(`/UserImage?userId=${userId()}`, { method: 'POST', headers: headers(picked.type), body: base64 });
        if (!res.ok) throw new Error(`${res.status} /UserImage`);
        forgetUser();
        setTag(String(Date.now()));
        setFile(undefined);
    };
    const remove = async () => {
        setError('');
        try {
            await api('/UserImage', { method: 'DELETE', query: { userId: userId() } });
            forgetUser();
            setTag(undefined);
        } catch (err) {
            setError(err instanceof Error ? err.message : String(err));
        }
    };
    return (
        <Form onSave={upload}>
            <Heading>Avatar</Heading>
            <div class="flex items-center space-x-6">
                <Show
                    when={tag()}
                    fallback={<Icon name="person" size={48} class="grid h-24 w-24 place-items-center rounded-full bg-raised text-muted" />}
                >
                    <img src={`/Users/${userId()}/Images/Primary?tag=${tag()}`} alt="" loading="lazy" class="h-24 w-24 rounded-full object-cover" />
                </Show>
                <div class="flex flex-col space-y-3">
                    <input
                        type="file"
                        accept="image/*"
                        class="focusable text-sm text-soft"
                        data-nav
                        onChange={(e) => setFile(e.currentTarget.files?.[0])}
                    />
                    <button type="button" class="focusable self-start rounded-lg bg-raised px-4 py-2 text-sm" data-nav onClick={remove}>
                        Supprimer
                    </button>
                </div>
            </div>
            <Show when={error()}>
                <Alert message={error()} />
            </Show>
        </Form>
    );
}

function Password() {
    const [current, setCurrent] = createSignal('');
    const [next, setNext] = createSignal('');
    return (
        <Form
            onSave={async () => {
                await api('/Users/Password', {
                    method: 'POST',
                    query: { userId: userId() },
                    body: { CurrentPw: current(), NewPw: next() },
                });
                setCurrent('');
                setNext('');
            }}
        >
            <Heading>Mot de passe</Heading>
            <label class="flex flex-col space-y-2 text-sm text-soft">
                Mot de passe actuel
                <input type="password" autocomplete="current-password" class={input} data-nav value={current()} onInput={(e) => setCurrent(e.currentTarget.value)} />
            </label>
            <label class="flex flex-col space-y-2 text-sm text-soft">
                Nouveau mot de passe
                <input type="password" autocomplete="new-password" class={input} data-nav value={next()} onInput={(e) => setNext(e.currentTarget.value)} />
            </label>
        </Form>
    );
}
