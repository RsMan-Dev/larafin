import { Show, createResource, createSignal } from 'solid-js';
import { userId } from '../../../lib/api';
import { Images_userDestroy, Images_userStore } from '../../../api/apis/Images';
import { Users_password } from '../../../api/apis/Users';
import Icon from '../../atoms/Icon';
import Alert from '../../atoms/Alert';
import { t } from '../../../lib/i18n';
import { base64 } from '../../../lib/files';
import { Form, Loaded, forgetUser, loadUser } from './common';
import type { UserDto } from './common';

/** Avatar and password, the two forms of the profile. */
export default function Profile() {
    const [res] = createResource(() => loadUser());
    return <Loaded res={res}>{(user) => <ProfileForms user={user} />}</Loaded>;
}

function ProfileForms(props: { user: UserDto }) {
    return (
        <div class="space-y-12">
            <Avatar tag={props.user.PrimaryImageTag ?? undefined} />
            <Password />
        </div>
    );
}

// As in jellyfin-web, the picture is stored as soon as it is picked or deleted: no save button.
function Avatar(props: { tag?: string }) {
    const [tag, setTag] = createSignal(props.tag);
    const [error, setError] = createSignal('');
    const run = async (call: () => Promise<unknown>, next?: string) => {
        setError('');
        try {
            await call();
            forgetUser();
            setTag(next);
        } catch (err) {
            setError(err instanceof Error ? err.message : String(err));
        }
    };
    const upload = async (picked: File) =>
        Images_userStore({ query: { userId: userId() }, body: await base64(picked), headers: { 'Content-Type': picked.type } });
    return (
        <section class="flex flex-col space-y-6">
            <h2 class="text-xl font-semibold">{t('prefs.profile.avatar')}</h2>
            <div class="flex items-center space-x-6">
                <Show
                    when={tag()}
                    fallback={<Icon name="person" size={48} class="grid h-24 w-24 place-items-center rounded-full bg-raised text-muted" />}
                >
                    <img src={`/Users/${userId()}/Images/Primary?tag=${tag()}`} alt="" loading="lazy" class="h-24 w-24 rounded-full object-cover" />
                </Show>
                <div class="flex flex-col space-y-3">
                    <label class="btn self-start" tabindex="0" data-nav>
                        {t('common.chooseImage')}
                        <input
                            type="file"
                            accept="image/*"
                            class="hidden"
                            onChange={(e) => {
                                const picked = e.currentTarget.files?.[0];
                                e.currentTarget.value = '';
                                if (picked) void run(() => upload(picked), String(Date.now()));
                            }}
                        />
                    </label>
                    <Show when={tag()}>
                        <button type="button" class="self-start" data-nav onClick={() => void run(() => Images_userDestroy({ query: { userId: userId() } }))}>
                            {t('common.delete')}
                        </button>
                    </Show>
                </div>
            </div>
            <Show when={error()}>
                <Alert text={error()} />
            </Show>
        </section>
    );
}

function Password() {
    const [current, setCurrent] = createSignal('');
    const [next, setNext] = createSignal('');
    return (
        <Form
            onSave={async () => {
                await Users_password({
                    query: { userId: userId() },
                    body: { CurrentPw: current(), NewPw: next() },
                });
                setCurrent('');
                setNext('');
            }}
        >
            <div class="form-grid">
                <h2 class="form-section">{t('prefs.profile.password')}</h2>
                <label class="form-field">
                    {t('prefs.profile.currentPassword')}
                    <input type="password" autocomplete="current-password" data-nav value={current()} onInput={(e) => setCurrent(e.currentTarget.value)} />
                </label>
                <label class="form-field">
                    {t('prefs.profile.newPassword')}
                    <input type="password" autocomplete="new-password" data-nav value={next()} onInput={(e) => setNext(e.currentTarget.value)} />
                </label>
            </div>
        </Form>
    );
}
