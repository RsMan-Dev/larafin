use larafin_device_profiles as client;
use larafin_stream_decision::DeviceProfile;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn a_playback_device_profile_is_stored_and_read_back(_app: Application) -> laravel::Result<()> {
    let profile: DeviceProfile = serde_json::from_value(json!({
        "DirectPlayProfiles": [{ "Type": "Video", "VideoCodec": "h264" }],
        "CodecProfiles": [{ "Type": "Video", "Codec": "h264", "Conditions": [
            { "Condition": "EqualsAny", "Property": "VideoProfile", "Value": "high|main", "IsRequired": true }
        ] }]
    }))
    .unwrap();
    let device = "client-profile-round-trip";
    assert!(client::load(device).await?.is_none());
    client::store(device, &profile).await?;
    let read = client::load(device).await?.expect("stored");
    assert_eq!(read.codec_profiles.len(), 1);
    assert!(client::supports(device, "h264", "high", "SDR").await?);
    assert!(!client::supports(device, "h264", "high 10", "HDR10").await?);
    assert!(!client::supports("client-profile-unknown", "h264", "high", "SDR").await?);
    Ok(())
}
