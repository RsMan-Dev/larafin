use larafin_db::MediaStream;

use super::Options;

pub(crate) fn hdr() -> MediaStream {
    MediaStream {
        kind: "Video".into(),
        codec: Some("hevc".into()),
        bit_depth: Some(10),
        color_transfer: Some("smpte2084".into()),
        ..Default::default()
    }
}

pub(crate) fn options(kind: &str) -> Options {
    let tonemap = Options {
        tonemapping_algorithm: "bt2390".into(),
        tonemapping_range: "auto".into(),
        ..Default::default()
    };
    Options {
        hardware_acceleration_type: kind.into(),
        enable_hardware_encoding: true,
        vaapi_device: "/dev/dri/renderD128".into(),
        ..tonemap
    }
}
