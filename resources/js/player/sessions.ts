import type { Session } from '../api/types.gen';

/**
 * The Jellyfin sessions this user may control: the same account, remote control on, not this web app.
 * Filtered here rather than on the server: Dashboard_sessions stays as Jellyfin defines it for other clients,
 * and an admin still sees other accounts' sessions from the API. Cast devices are not account-bound, so they skip this.
 */
export function ownRemoteSessions(list: Session[], uid: string): Session[] {
    return list.filter((s) => s.UserId === uid && s.DeviceId !== 'larafin-web' && s.SupportsRemoteControl);
}

/** The session still controllable under this id, else `undefined`: a closed socket drops `SupportsRemoteControl`. */
export function liveSession(list: Session[], id: string): Session | undefined {
    return list.find((s) => s.Id === id && s.SupportsRemoteControl);
}
