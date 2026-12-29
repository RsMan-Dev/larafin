//! Playback decisions against real client profiles (Jellyfin web, Android TV), compared to Jellyfin 10.11.
use app::models::{Item, Library, Stored, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{json, Value};

const WEB: &str = include_str!("fixtures/device_profiles/web.json");
const ANDROID_TV: &str = include_str!("fixtures/device_profiles/android_tv.json");

const AUTH: &str = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;

fn hevc_hdr() -> Value {
    json!({ "index": 0, "type": "Video", "codec": "hevc", "profile": "Main 10", "level": 150.0, "bit_depth": 10, "width": 3840, "height": 2160,
        "real_frame_rate": 23.976025, "average_frame_rate": 23.976025, "color_transfer": "smpte2084", "bit_rate": 15_000_000 })
}

fn h264_high() -> Value {
    json!({ "index": 0, "type": "Video", "codec": "h264", "profile": "High", "level": 51.0, "bit_depth": 8, "width": 1920, "height": 1080,
        "real_frame_rate": 23.976025, "average_frame_rate": 23.976025, "ref_frames": 4, "bit_rate": 8_000_000 })
}

fn ac3_51() -> Value {
    json!({ "index": 1, "type": "Audio", "codec": "ac3", "channels": 6, "bit_rate": 640_000, "sample_rate": 48_000, "is_default": true })
}

fn aac_51() -> Value {
    json!({ "index": 1, "type": "Audio", "codec": "aac", "profile": "LC", "channels": 6, "bit_rate": 384_000, "sample_rate": 48_000, "is_default": true })
}

fn subtitles() -> Vec<Value> {
    vec![
        json!({ "index": 2, "type": "Subtitle", "codec": "subrip", "language": "eng" }),
        json!({ "index": 3, "type": "Subtitle", "codec": "hdmv_pgs_subtitle", "language": "eng" }),
        json!({ "index": 4, "type": "Subtitle", "codec": "ass", "language": "eng" }),
    ]
}

async fn movie(container: &str, streams: Vec<Value>) -> laravel::Result<Item> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let media = json!({ "container": container, "streams": streams });
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    item.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(item)
}

async fn play(app: &Application, item: &Item, profile: &str, extra: Value) -> Value {
    let user = User::factory().create().await.unwrap();
    let login = app.post("/Users/AuthenticateByName").header("authorization", AUTH).json(json!({ "Username": user.name, "Pw": "password" })).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();
    let mut body = json!({ "DeviceProfile": serde_json::from_str::<Value>(profile).unwrap() });
    body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let auth = format!(r#"{AUTH}, Token="{token}""#);
    app.post(format!("/Items/{}/PlaybackInfo", item.id.simple())).header("authorization", auth).json(body).await.assert_ok().json()["MediaSources"][0].clone()
}

fn transcoding_url(source: &Value) -> String {
    source["TranscodingUrl"].as_str().unwrap_or_default().to_owned()
}

#[laravel::test]
async fn android_tv_transcodes_hdr_hevc_down_to_its_resolution(app: Application) -> laravel::Result<()> {
    let item = movie("mkv", [vec![hevc_hdr(), ac3_51()], subtitles()].concat()).await?;
    let source = play(&app, &item, ANDROID_TV, json!({})).await;
    assert_eq!(source["SupportsDirectPlay"], false);
    assert_eq!(source["TranscodingSubProtocol"], "hls");
    assert_eq!(source["TranscodingContainer"], "ts");
    let url = transcoding_url(&source);
    let start = format!("/videos/{}/master.m3u8?DeviceId=d1&MediaSourceId={}&VideoCodec=hevc,h264&AudioCodec=", item.id, item.id.simple());
    assert!(url.starts_with(&start), "{url}");
    for part in ["&MaxWidth=1920&MaxHeight=1080&SegmentContainer=ts&PlaySessionId=", "&hevc-level=150&hevc-videobitdepth=10&hevc-profile=main10&",
        "&hevc-rangetype=SDR,HDR10,HLG&", "&h264-level=51&h264-maxrefframes=12&", "&TranscodeReasons=VideoResolutionNotSupported"] {
        assert!(url.contains(part), "{part} missing in {url}");
    }
    // Text subtitles go out as files, image ones are burnt in; ASS is drawn in too, as its profile asks.
    let streams = &source["MediaStreams"];
    assert_eq!(streams[2]["DeliveryMethod"], "External");
    assert_eq!(streams[2]["IsExternalUrl"], false);
    assert!(streams[2]["DeliveryUrl"].as_str().unwrap().starts_with(&format!("/Videos/{}/{}/Subtitles/2/0/Stream.srt?ApiKey=", item.id, item.id.simple())));
    assert_eq!(streams[3]["DeliveryMethod"], "Encode");
    assert_eq!(streams[4]["DeliveryMethod"], "Encode");
    Ok(())
}

#[laravel::test]
async fn web_client_gets_an_encoded_film_in_ts_with_a_stereo_down_mix(app: Application) -> laravel::Result<()> {
    let item = movie("mkv", [vec![hevc_hdr(), aac_51()], subtitles()].concat()).await?;
    let source = play(&app, &item, WEB, json!({})).await;
    // Not as Jellyfin, which takes the first profile, in fMP4: only MPEG-TS follows the link without starting again.
    assert_eq!(source["TranscodingContainer"], "ts");
    let url = transcoding_url(&source);
    for part in ["&VideoCodec=h264&AudioCodec=aac,mp3&AudioStreamIndex=1&", "&SegmentContainer=ts&MinSegments=1&PlaySessionId=",
        "&TranscodingMaxAudioChannels=2&RequireAvc=false&EnableAudioVbrEncoding=true&", "&h264-rangetype=SDR&h264-level=52&h264-deinterlace=true&"] {
        assert!(url.contains(part), "{part} missing in {url}");
    }
    let reasons = url.split("&TranscodeReasons=").nth(1).unwrap();
    assert_eq!(reasons, "VideoCodecNotSupported,AudioChannelsNotSupported&ClientMaxBitrate=120000000");
    // Jellyfin writes the down-mix into the track the client reads.
    assert_eq!(source["MediaStreams"][1]["Channels"], 2);
    let streams = &source["MediaStreams"];
    assert!(streams[2]["DeliveryUrl"].as_str().unwrap().contains("/Subtitles/2/0/Stream.vtt?ApiKey="));
    assert!(streams[4]["DeliveryUrl"].as_str().unwrap().contains("/Subtitles/4/0/Stream.ass?ApiKey="));
    assert_eq!(streams[3]["DeliveryMethod"], "Encode");
    Ok(())
}

#[laravel::test]
async fn h264_high_with_aac_plays_directly(app: Application) -> laravel::Result<()> {
    let aac = json!({ "index": 1, "type": "Audio", "codec": "aac", "profile": "LC", "channels": 2, "bit_rate": 192_000, "sample_rate": 48_000, "is_default": true });
    let item = movie("mp4", vec![h264_high(), aac]).await?;
    for profile in [WEB, ANDROID_TV] {
        let source = play(&app, &item, profile, json!({})).await;
        assert_eq!(source["SupportsDirectPlay"], true);
        assert_eq!(source["SupportsDirectStream"], true);
        assert!(source.get("TranscodingUrl").is_none(), "{source}");
        assert!(source.get("DefaultSubtitleStreamIndex").is_none());
    }
    Ok(())
}

#[laravel::test]
async fn the_bitrate_limit_is_shared_between_video_and_audio(app: Application) -> laravel::Result<()> {
    let item = movie("mkv", vec![hevc_hdr(), ac3_51()]).await?;
    let source = play(&app, &item, ANDROID_TV, json!({ "MaxStreamingBitrate": 4_000_000 })).await;
    let url = transcoding_url(&source);
    // 4 Mbit/s leaves 640 kbit/s to 5.1 audio, the rest to the video.
    assert!(url.contains("&VideoBitrate=3360000&AudioBitrate=640000&"), "{url}");
    let source = play(&app, &item, ANDROID_TV, json!({ "MaxStreamingBitrate": 1_000_000, "AllowAudioStreamCopy": false })).await;
    let url = transcoding_url(&source);
    assert!(url.contains("&VideoBitrate=616000&AudioBitrate=384000&"), "{url}");
    assert!(url.ends_with("&allowAudioStreamCopy=false"), "{url}");
    Ok(())
}

/// As it is first: HEVC goes to a browser in fMP4, the only container it takes it in, and H.264 in MPEG-TS. On a link too slow for
/// it, HEVC starts again in H.264, in MPEG-TS.
#[laravel::test]
async fn a_browser_gets_the_file_s_own_video_in_what_can_carry_it(app: Application) -> laravel::Result<()> {
    let profile = json!({ "MaxStreamingBitrate": 120_000_000, "DirectPlayProfiles": [], "CodecProfiles": [], "SubtitleProfiles": [], "TranscodingProfiles": [
        { "Container": "mp4", "Type": "Video", "Protocol": "hls", "Context": "Streaming", "VideoCodec": "av1,hevc,h264", "AudioCodec": "aac,opus" },
        { "Container": "ts", "Type": "Video", "Protocol": "hls", "Context": "Streaming", "VideoCodec": "h264", "AudioCodec": "aac,mp3" },
    ] }).to_string();
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let aac = json!({ "index": 1, "type": "Audio", "codec": "aac", "profile": "LC", "channels": 2, "bit_rate": 192_000, "sample_rate": 48_000, "is_default": true });
    let film = async |name: &'static str, video: Value| -> laravel::Result<Item> {
        let mut item = create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, runtime_seconds: 100 }).await?;
        item.save_media(serde_json::from_value::<Stored>(json!({ "container": "mkv", "bitrate": 12_000_000, "streams": [video, aac.clone()] })).unwrap()).await?;
        Ok(item)
    };
    let (hevc, h264) = (film("Hevc", hevc_hdr()).await?, film("H264", h264_high()).await?);
    let container = async |item: &Item, max: i64| play(&app, item, &profile, json!({ "MaxStreamingBitrate": max })).await["TranscodingContainer"].clone();
    assert_eq!(container(&hevc, 120_000_000).await, "mp4");
    assert_eq!(container(&h264, 120_000_000).await, "ts");
    assert_eq!(container(&hevc, 5_000_000).await, "ts");
    Ok(())
}

#[laravel::test]
async fn a_container_bitrate_over_the_limit_transcodes(app: Application) -> laravel::Result<()> {
    let aac = json!({ "index": 1, "type": "Audio", "codec": "aac", "profile": "LC", "channels": 2, "bit_rate": 192_000, "sample_rate": 48_000, "is_default": true });
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let media = json!({ "container": "mp4", "bitrate": 12_000_000, "streams": [h264_high(), aac] });
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    item.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let over = play(&app, &item, WEB, json!({ "MaxStreamingBitrate": 10_000_000 })).await;
    assert_eq!((over["Bitrate"].as_i64(), over["SupportsDirectPlay"].as_bool()), (Some(12_000_000), Some(false)));
    assert!(transcoding_url(&over).ends_with("&TranscodeReasons=ContainerBitrateExceedsLimit&ClientMaxBitrate=10000000"), "{over}");
    let under = play(&app, &item, WEB, json!({ "MaxStreamingBitrate": 15_000_000 })).await;
    assert_eq!(under["SupportsDirectPlay"], true);
    Ok(())
}

/// Jellyfin 12.4's TranscodingUrl for a forced transcode of the second AAC track, ids and session keys removed; but for the web
/// client's container, MPEG-TS here (`web_client_gets_an_encoded_film_in_ts_with_a_stereo_down_mix`).
#[laravel::test]
async fn a_forced_second_aac_track_asks_what_jellyfin_asks(app: Application) -> laravel::Result<()> {
    let video = json!({ "index": 0, "type": "Video", "codec": "h264", "profile": "Constrained Baseline", "level": 31.0, "bit_depth": 8, "width": 1280, "height": 720,
        "real_frame_rate": 24.0, "average_frame_rate": 24.0, "ref_frames": 1, "bit_rate": 2_569_739, "pixel_format": "yuv420p", "is_interlaced": false });
    let aac = |index: i64, language: &str| json!({ "index": index, "type": "Audio", "codec": "aac", "profile": "LC", "channels": 2, "bit_rate": 192_000, "sample_rate": 48_000, "language": language, "is_default": index == 1 });
    let srt = json!({ "index": 3, "type": "Subtitle", "codec": "subrip", "language": "fra" });
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let media = json!({ "container": "mkv", "bitrate": 2_953_739, "streams": [video, aac(1, "eng"), aac(2, "fra"), srt] });
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 30 }).await?;
    item.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    let strip = |url: String| url.split('&').filter(|p| !["PlaySessionId=", "ApiKey=", "Tag="].iter().any(|k| p.starts_with(k))).collect::<Vec<_>>().join("&");
    for (profile, expected) in [
        (ANDROID_TV, "VideoCodec=hevc,h264&AudioCodec=aac&AudioStreamIndex=2&VideoBitrate=19808000&AudioBitrate=192000&AudioSampleRate=48000&MaxFramerate=24&MaxWidth=1920&MaxHeight=1080&SegmentContainer=ts&EnableSubtitlesInManifest=True&RequireAvc=false&EnableAudioVbrEncoding=true&h264-level=31&h264-videobitdepth=8&h264-profile=constrainedbaseline&h264-audiochannels=2&aac-profile=lc&hevc-profile=main,main10&hevc-rangetype=SDR,HDR10,HLG&h264-maxrefframes=12&aac-audiochannels=6&TranscodeReasons=DirectPlayError&ClientMaxBitrate=20000000"),
        (WEB, "VideoCodec=h264&AudioCodec=aac&AudioStreamIndex=2&VideoBitrate=119808000&AudioBitrate=192000&AudioSampleRate=48000&MaxFramerate=24&SegmentContainer=ts&MinSegments=1&TranscodingMaxAudioChannels=2&RequireAvc=false&EnableAudioVbrEncoding=true&h264-level=31&h264-videobitdepth=8&h264-profile=constrainedbaseline&h264-audiochannels=2&aac-profile=lc&h264-rangetype=SDR&h264-deinterlace=true&TranscodeReasons=SecondaryAudioNotSupported&ClientMaxBitrate=120000000"),
    ] {
        let max = serde_json::from_str::<Value>(profile).unwrap()["MaxStreamingBitrate"].clone();
        let source = play(&app, &item, profile, json!({ "EnableDirectPlay": false, "EnableDirectStream": false, "AudioStreamIndex": 2, "MaxStreamingBitrate": max, "MediaSourceId": item.id.simple().to_string() })).await;
        let url = strip(transcoding_url(&source));
        let start = format!("/videos/{}/master.m3u8?DeviceId=d1&MediaSourceId={}&", item.id, item.id.simple());
        assert_eq!(url, format!("{start}{expected}"));
        assert_eq!(source["MediaStreams"][3]["DeliveryMethod"], "External");
    }
    Ok(())
}

#[laravel::test]
async fn an_unsupported_audio_codec_is_named_next_to_the_video_one(app: Application) -> laravel::Result<()> {
    let av1 = json!({ "index": 0, "type": "Video", "codec": "av1", "width": 1280, "height": 720, "real_frame_rate": 24.0, "bit_rate": 2_000_000 });
    let opus = json!({ "index": 1, "type": "Audio", "codec": "opus", "channels": 2, "bit_rate": 96_000, "sample_rate": 48_000, "is_default": true });
    let item = movie("mkv", vec![av1, opus]).await?;
    let url = transcoding_url(&play(&app, &item, ANDROID_TV, json!({})).await);
    assert!(url.contains("TranscodeReasons=VideoCodecNotSupported,AudioCodecNotSupported"), "{url}");
    Ok(())
}

#[laravel::test]
async fn without_a_device_profile_the_stored_source_comes_back_untouched(app: Application) -> laravel::Result<()> {
    let item = movie("mkv", [vec![h264_high(), aac_51()], subtitles()].concat()).await?;
    let user = User::factory().create().await?;
    let token = app.post("/Users/AuthenticateByName").header("authorization", AUTH).json(json!({ "Username": user.name, "Pw": "password" })).await.json()["AccessToken"].as_str().unwrap().to_owned();
    let auth = format!(r#"{AUTH}, Token="{token}""#);
    let source = app.get(format!("/Items/{}/PlaybackInfo", item.id.simple())).header("authorization", auth).await.assert_ok().json()["MediaSources"][0].clone();
    assert_eq!((&source["SupportsDirectPlay"], &source["SupportsDirectStream"], &source["TranscodingSubProtocol"]), (&json!(true), &json!(true), &json!("http")));
    assert!(source.get("TranscodingUrl").is_none() && source.get("TranscodingContainer").is_none());
    assert!(source["MediaStreams"][2].get("DeliveryMethod").is_none() && source["MediaStreams"][2].get("DeliveryUrl").is_none());
    Ok(())
}
