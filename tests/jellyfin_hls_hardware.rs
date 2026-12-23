use app::models::{Item, Library, Stored, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A fake ffmpeg built with NVENC, CUDA, Vulkan and libplacebo, that logs its arguments and fails to encode `broken.mkv`
/// on the GPU.
fn fake_app() -> Application {
    static APPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("larafin-hls-hardware-test-{}-{}", std::process::id(), APPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let calls = dir.join("calls").display().to_string();
        let ffmpeg = format!(
            "#!/bin/sh\necho \"$*\" >> '{calls}'\ncase \"$*\" in\n*-encoders*) echo ' V....D h264_nvenc NVIDIA'; echo ' V....D hevc_nvenc NVIDIA';;\n*-filters*) echo ' ... libplacebo V->V x'; echo ' ... zscale V->V x'; echo ' ... tonemap V->V x';;\n*-hwaccels*) printf 'Hardware acceleration methods:\\ncuda\\nvulkan\\n';;\n*broken.mkv*nvenc*) echo 'no device' >&2; exit 1;;\n*\"-f hls\"*) s=0; p=; v=; for a in \"$@\"; do case \"$v\" in -start_number) s=$a;; -hls_segment_filename) p=$a;; esac; v=$a; done; for i in 0 1 2; do echo segment > \"$(printf \"$p\" $((s + i)))\"; done;;\n*) echo segment;;\nesac\n"
        );
        std::fs::write(dir.join("ffmpeg"), ffmpeg).unwrap();
        std::fs::set_permissions(dir.join("ffmpeg"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    app::testing::configure()
        .with_envs([
            ("FFMPEG", dir.join("ffmpeg").display().to_string()),
            ("MEDIA_ROOT", dir.display().to_string()),
            ("TRANSCODE_DIR", dir.join("transcodes").display().to_string()),
        ])
        .create()
}

fn calls(file: &str) -> Vec<String> {
    let ffmpeg = laravel::config().section::<app::config::transcoding::Transcoding>().ffmpeg.clone();
    let log = std::fs::read_to_string(std::path::Path::new(&ffmpeg).with_file_name("calls")).unwrap_or_default();
    log.lines().filter(|l| l.contains(file) && l.contains("mpegts")).map(str::to_owned).collect()
}

async fn film(path: &str, video: serde_json::Value) -> laravel::Result<Item> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let audio = json!({ "index": 1, "type": "Audio", "codec": "aac", "channels": 2 });
    let media = json!({ "container": "mkv", "streams": [video, audio] });
    let mut film = create!(Item {
        library_id: library.id,
        kind: "Movie",
        name: "Film",
        sort_name: "Film",
        runtime_seconds: 16,
        path: path
    })
    .await?;
    film.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(film)
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test(app = fake_app)]
async fn nvenc_tone_maps_hdr_and_falls_back_to_software_when_it_fails(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let options = json!({ "HardwareAccelerationType": "nvenc", "EnableTonemapping": true });
    laravel::storage::disk("local")?.put("jellyfin/configuration/encoding.json", options.to_string().into_bytes()).await?;
    let token = token(&app, &User::factory().create().await?).await;
    let query = format!("VideoCodec=h264&AudioCodec=aac&AllowVideoStreamCopy=false&VideoBitrate=10000000&ClientMaxBitrate=10128000&ApiKey={token}");
    let hdr = json!({ "index": 0, "type": "Video", "codec": "hevc", "width": 3840, "height": 2160, "bit_rate": 20_000_000,
        "bit_depth": 10, "pixel_format": "yuv420p10le", "color_transfer": "smpte2084", "color_primaries": "bt2020" });
    let id = film("hdr.mkv", hdr).await?.id.simple().to_string();
    app.get(format!("/Videos/{id}/hls1/main/0.ts?{query}")).await.assert_ok();
    let call = calls("hdr.mkv").concat();
    // The rung just under the device's max, less the audio's share: ResolutionNormalizer fits it in 1920 pixels.
    assert!(
        call.contains("-init_hw_device vulkan=vk -filter_hw_device vk")
            && call.contains("setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc,scale=w='min(iw,1920)'")
            && call.contains("libplacebo=") && call.contains("tonemapping=bt.2390")
            && call.contains("-c:v h264_nvenc -preset p1 -b:v 9017804 -maxrate 9017804 -bufsize 18035608"),
        "{call}"
    );
    let sdr = json!({ "index": 0, "type": "Video", "codec": "h264", "width": 1920, "height": 1080, "bit_depth": 8 });
    let id = film("sdr.mkv", sdr.clone()).await?.id.simple().to_string();
    app.get(format!("/Videos/{id}/hls1/main/0.ts?{query}")).await.assert_ok();
    let call = calls("sdr.mkv").concat();
    assert!(call.contains("-hwaccel cuda -hwaccel_output_format cuda") && call.contains("scale_cuda=") && !call.contains("tonemap"), "{call}");
    let id = film("broken.mkv", sdr).await?.id.simple().to_string();
    app.get(format!("/Videos/{id}/hls1/main/0.ts?{query}")).await.assert_ok();
    let calls = calls("broken.mkv");
    assert!(calls.len() == 2 && calls[0].contains("h264_nvenc") && calls[1].contains("-c:v libx264"), "{calls:?}");
    Ok(())
}
