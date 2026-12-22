// @vitest-environment node
import { describe, expect, it } from 'vite-plus/test';
import type { Session } from '../api/types.gen';
import { liveSession, ownRemoteSessions } from './sessions';

const session = (over: Partial<Session>): Session =>
    ({ Id: 's', UserId: 'me', DeviceId: 'tv', DeviceName: 'TV', SupportsRemoteControl: true, ...over }) as Session;

describe('ownRemoteSessions', () => {
    const list = [
        session({ Id: 'mine', UserId: 'me' }),
        session({ Id: 'other-account', UserId: 'admin-of-someone-else' }),
        session({ Id: 'no-remote', UserId: 'me', SupportsRemoteControl: false }),
        session({ Id: 'this-web-app', UserId: 'me', DeviceId: 'larafin-web' }),
    ];

    it('keeps only the signed-in account’s controllable sessions, even when other accounts are controllable', () => {
        expect(ownRemoteSessions(list, 'me').map((s) => s.Id)).toEqual(['mine']);
    });

    it('shows nothing for a user with no sessions of their own', () => {
        expect(ownRemoteSessions(list, 'nobody')).toEqual([]);
    });
});

describe('liveSession', () => {
    it('finds the session while its socket is open', () => {
        expect(liveSession([session({ Id: 'a' })], 'a')?.Id).toBe('a');
    });

    it('drops a session whose socket closed (no longer SupportsRemoteControl)', () => {
        expect(liveSession([session({ Id: 'a', SupportsRemoteControl: false })], 'a')).toBeUndefined();
    });

    it('drops a session that is gone', () => {
        expect(liveSession([session({ Id: 'b' })], 'a')).toBeUndefined();
    });
});
