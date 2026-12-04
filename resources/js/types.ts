export type SharedProps = {
    name: string;
    status: string | null;
    is_admin: boolean;
    api: { token: string; user_id: string } | null;
    theme: 'jellyfin' | 'elegantfin';
};

export type UserData = {
    Played?: boolean;
    IsFavorite?: boolean;
    PlaybackPositionTicks?: number;
    PlayedPercentage?: number;
    UnplayedItemCount?: number;
    PlayCount?: number;
    LastPlayedDate?: string;
};

export type BaseItem = {
    Id: string;
    Name: string;
    Type: string;
    ServerId?: string;
    ParentId?: string;
    SeriesId?: string;
    SeriesName?: string;
    SeasonId?: string;
    SeasonName?: string;
    IndexNumber?: number;
    ParentIndexNumber?: number;
    ChildCount?: number;
    RecursiveItemCount?: number;
    ImageTags?: Record<string, string>;
    BackdropImageTags?: string[];
    ParentBackdropItemId?: string;
    ParentBackdropImageTags?: string[];
    ParentThumbItemId?: string;
    ParentThumbImageTag?: string;
    ParentLogoItemId?: string;
    ParentLogoImageTag?: string;
    SeriesPrimaryImageTag?: string;
    SeriesThumbImageTag?: string;
    PrimaryImageAspectRatio?: number;
    ProductionYear?: number;
    PremiereDate?: string;
    EndDate?: string;
    Status?: string;
    RunTimeTicks?: number;
    DateCreated?: string;
    OfficialRating?: string;
    CommunityRating?: number;
    CriticRating?: number;
    Overview?: string;
    Taglines?: string[];
    OriginalTitle?: string;
    SortName?: string;
    Genres?: string[];
    GenreItems?: { Name: string; Id: string }[];
    Studios?: { Name: string; Id: string }[];
    People?: { Name: string; Id: string; Role?: string; Type: string; PrimaryImageTag?: string }[];
    Tags?: string[];
    MediaType?: string;
    IsFolder?: boolean;
    CollectionType?: string;
    LocationType?: string;
    Container?: string;
    MediaSources?: unknown[];
    MediaStreams?: {
        Type: string;
        Codec?: string;
        DisplayTitle?: string;
        Language?: string;
        IsDefault?: boolean;
        Index: number;
    }[];
    Chapters?: unknown[];
    LocalTrailerCount?: number;
    RemoteTrailers?: { Url: string; Name?: string }[];
    ExternalUrls?: { Name: string; Url: string }[];
    ProviderIds?: Record<string, string>;
    Width?: number;
    Height?: number;
    UserData?: UserData;
    [key: string]: unknown;
};

export type ItemsResult = { Items: BaseItem[]; TotalRecordCount: number; StartIndex?: number };

export type CardShape = 'portrait' | 'backdrop' | 'square';
