export type Tuner = { Id?: string; Type: string; Url: string; FriendlyName?: string | null; TunerCount?: number };
export type Provider = { Id: string; Type: string; Path: string };
export type LiveTvConfig = { TunerHosts?: Tuner[]; ListingProviders?: Provider[] } & Record<string, unknown>;
export type NameValue = { Name: string; Value: string };
export type Mapping = { Name: string; ProviderChannelName: string; ProviderChannelId: string; Id: string };
export type MappingOptions = { TunerChannels: NameValue[]; ProviderChannels: NameValue[]; Mappings: Mapping[]; ProviderName: string };
