export type Schedule = { Id: number; UserId: string; DayOfWeek: string; StartHour: number; EndHour: number };

export type Policy = {
    IsAdministrator: boolean;
    IsDisabled: boolean;
    EnableRemoteAccess: boolean;
    EnableMediaPlayback: boolean;
    EnableAudioPlaybackTranscoding: boolean;
    EnableVideoPlaybackTranscoding: boolean;
    EnablePlaybackRemuxing: boolean;
    EnableContentDeletion: boolean;
    EnableRemoteControlOfOtherUsers: boolean;
    EnableSharedDeviceControl: boolean;
    EnableAllFolders: boolean;
    EnabledFolders: string[];
    EnableAllDevices: boolean;
    EnabledDevices: string[];
    MaxParentalRating: number | null;
    BlockUnratedItems: string[];
    AllowedTags: string[];
    BlockedTags: string[];
    AccessSchedules: Schedule[];
    RemoteClientBitrateLimit: number;
    LoginAttemptsBeforeLockout: number;
    MaxActiveSessions: number;
};

export type BoolKey = { [K in keyof Policy]: Policy[K] extends boolean ? K : never }[keyof Policy];

export type AdminUser = { Id: string; Name: string; LastActivityDate: string | null; PrimaryImageTag?: string; Policy: Policy };

export type Paged<T> = { Items: T[]; TotalRecordCount: number };
