//! The graphics card: the device a job names, the decoder and the filters that work on it, and the upload of a frame made in
//! memory to an encoder that only takes its own.
use ffmpeg_next as ff;
use ff::ffi;
use ff::format::Pixel;
use ff::{filter, frame};
use serde::Deserialize;
use std::collections::HashMap;
use std::ffi::{CStr, CString};

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Hardware {
    /// The type of device, as ffmpeg names it: `cuda`, `vaapi`, `amf`…
    pub device: String,
    /// Its path or number; absent for the first one.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub options: HashMap<String, String>,
    /// The type of device made from it for the encoder: `qsv` from `vaapi`.
    #[serde(default)]
    pub derive: Option<String>,
    /// The filters take the card's frames: the decoder makes them there when it can, or they are sent to it.
    #[serde(default)]
    pub frames: bool,
}

/// A reference to one of ffmpeg's shared buffers.
struct Buffer(*mut ffi::AVBufferRef);

// SAFETY: ffmpeg counts the references atomically, and a device may be used from several threads.
unsafe impl Send for Buffer {}

impl Buffer {
    fn again(&self) -> *mut ffi::AVBufferRef {
        // SAFETY: a live reference, copied.
        unsafe { ffi::av_buffer_ref(self.0) }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: our own reference, given back once.
        unsafe { ffi::av_buffer_unref(&mut self.0) }
    }
}

pub struct Card {
    kind: ffi::AVHWDeviceType,
    device: Buffer,
    /// The encoder's own device, when it is made from the other.
    derived: Option<Buffer>,
    pub frames: bool,
}

fn text(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| "hardware: a name holds a zero".to_string())
}

fn kind(name: &str) -> Result<ffi::AVHWDeviceType, String> {
    let c = text(name)?;
    // SAFETY: a string that lives through the call.
    let kind = unsafe { ffi::av_hwdevice_find_type_by_name(c.as_ptr()) };
    if kind == ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_NONE { Err(format!("hardware: no device type {name}")) } else { Ok(kind) }
}

fn failed(what: &str, code: i32) -> String {
    format!("hardware: {what}: {}", ff::Error::from(code))
}

impl Card {
    pub fn open(job: &Hardware) -> Result<Self, String> {
        let main = kind(&job.device)?;
        let path = job.path.as_deref().filter(|p| !p.is_empty()).map(text).transpose()?;
        let mut options = ff::Dictionary::new();
        job.options.iter().for_each(|(k, v)| options.set(k, v));
        let mut device = std::ptr::null_mut();
        // SAFETY: the pointers live through the call, which fills `device` when it succeeds.
        let code = unsafe { ffi::av_hwdevice_ctx_create(&mut device, main, path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()), options.as_mut_ptr(), 0) };
        if code < 0 {
            return Err(failed(&format!("{} does not open", job.device), code));
        }
        let device = Buffer(device);
        let derived = match &job.derive {
            None => None,
            Some(name) => {
                let mut made = std::ptr::null_mut();
                // SAFETY: as above, from a live device.
                let code = unsafe { ffi::av_hwdevice_ctx_create_derived(&mut made, kind(name)?, device.0, 0) };
                if code < 0 {
                    return Err(failed(&format!("no {name} from {}", job.device), code));
                }
                Some(Buffer(made))
            }
        };
        Ok(Card { kind: main, device, derived, frames: job.frames })
    }

    /// Has the decoder make its frames on the card, when the card decodes this codec; `held`: the frames kept outside of it.
    pub fn decode(&self, ctx: &mut ff::codec::context::Context, held: i32) {
        let Some(codec) = ff::decoder::find(ctx.id()) else { return };
        let method = ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32;
        // SAFETY: the codec's list of configurations, read until its end; the context is not open yet.
        unsafe {
            let config = (0..).map(|n| ffi::avcodec_get_hw_config(codec.as_ptr(), n)).take_while(|c| !c.is_null());
            let Some(config) = config.into_iter().find(|&c| (*c).methods & method != 0 && (*c).device_type == self.kind) else { return };
            let c = ctx.as_mut_ptr();
            (*c).hw_device_ctx = self.device.again();
            (*c).extra_hw_frames = held;
            (*c).opaque = (*config).pix_fmt as i32 as usize as *mut std::ffi::c_void;
            (*c).get_format = Some(choose);
        }
    }

    /// Gives the device to the filters that need one (`hwupload`), before the graph is checked.
    pub fn filters(&self, graph: &mut filter::Graph) {
        // SAFETY: the graph's own list; the reference given is freed with the filter.
        unsafe {
            let g = graph.as_mut_ptr();
            for n in 0..(*g).nb_filters as usize {
                let f = *(*g).filters.add(n);
                if (*(*f).filter).flags & ffi::AVFILTER_FLAG_HWDEVICE as i32 != 0 && (*f).hw_device_ctx.is_null() {
                    (*f).hw_device_ctx = self.device.again();
                }
            }
        }
    }

    /// Readies an encoder that is not open yet for frames like `first`: on the card, they bring their pool; in memory, an
    /// encoder that takes only the card's gets a pool of `width` x `height`, which `upload` fills.
    pub fn encoder(&self, ctx: *mut ffi::AVCodecContext, first: &frame::Video, uploads: bool) -> Result<Option<Pool>, String> {
        let device = self.derived.as_ref().unwrap_or(&self.device);
        // SAFETY: the context is not open and the frame is read only.
        unsafe {
            let frames = (*first.as_ptr()).hw_frames_ctx;
            if !frames.is_null() {
                (*ctx).hw_frames_ctx = ffi::av_buffer_ref(frames);
                (*ctx).pix_fmt = (*first.as_ptr()).format_enum();
                (*ctx).sw_pix_fmt = (*((*frames).data as *const ffi::AVHWFramesContext)).sw_format;
                return Ok(None);
            }
            if !uploads {
                (*ctx).hw_device_ctx = device.again();
                return Ok(None);
            }
            let pool = Buffer(ffi::av_hwframe_ctx_alloc(device.0));
            if pool.0.is_null() {
                return Err("hardware: no frame pool".into());
            }
            let p = (*pool.0).data as *mut ffi::AVHWFramesContext;
            let constraints = ffi::av_hwdevice_get_hwframe_constraints(device.0, std::ptr::null());
            if constraints.is_null() || (*constraints).valid_hw_formats.is_null() {
                return Err("hardware: the device names no frame format".into());
            }
            (*p).format = *(*constraints).valid_hw_formats;
            ffi::av_hwframe_constraints_free(&mut { constraints });
            (*p).sw_format = ffi::AVPixelFormat::AV_PIX_FMT_NV12;
            (*p).width = (*ctx).width;
            (*p).height = (*ctx).height;
            (*p).initial_pool_size = POOL;
            let code = ffi::av_hwframe_ctx_init(pool.0);
            if code < 0 {
                return Err(failed("no frame pool", code));
            }
            (*ctx).hw_frames_ctx = pool.again();
            (*ctx).pix_fmt = (*p).format;
            (*ctx).sw_pix_fmt = (*p).sw_format;
            Ok(Some(Pool(pool)))
        }
    }
}

/// The frames an encoder may hold while the next is sent: its references and those it works on.
const POOL: i32 = 20;

trait Format {
    unsafe fn format_enum(&self) -> ffi::AVPixelFormat;
}

impl Format for ffi::AVFrame {
    unsafe fn format_enum(&self) -> ffi::AVPixelFormat {
        // SAFETY: a video frame's format is one of the enumeration's.
        unsafe { std::mem::transmute::<i32, ffi::AVPixelFormat>(self.format) }
    }
}

/// The decoder's choice among the formats it can make of this stream: the card's, else the first in memory.
unsafe extern "C" fn choose(ctx: *mut ffi::AVCodecContext, formats: *const ffi::AVPixelFormat) -> ffi::AVPixelFormat {
    // SAFETY: a list that ends with NONE, from the decoder that calls.
    unsafe {
        let wanted = (*ctx).opaque as usize as i32;
        let mut at = formats;
        while *at != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
            if *at as i32 == wanted {
                return *at;
            }
            at = at.add(1);
        }
        ffi::avcodec_default_get_format(ctx, formats)
    }
}

/// Whether the frame is on a card.
pub fn on_card(f: &frame::Video) -> bool {
    // SAFETY: a plain field.
    unsafe { !(*f.as_ptr()).hw_frames_ctx.is_null() }
}

/// The bits of each sample of the frame's format.
pub fn depth(format: Pixel) -> i32 {
    // SAFETY: the description is static.
    unsafe { ffi::av_pix_fmt_desc_get(format.into()).as_ref().map_or(8, |d| d.comp[0].depth) }
}

/// The card's frames an encoder reads.
pub struct Pool(Buffer);

impl Pool {
    /// A copy on the card of `f`, a frame in NV12.
    pub fn upload(&self, f: &frame::Video) -> Result<frame::Video, String> {
        let mut out = frame::Video::empty();
        // SAFETY: two frames of ours, and the pool's own allocation.
        unsafe {
            let code = ffi::av_hwframe_get_buffer(self.0.0, out.as_mut_ptr(), 0);
            if code < 0 {
                return Err(failed("no free frame", code));
            }
            let code = ffi::av_hwframe_transfer_data(out.as_mut_ptr(), f.as_ptr(), 0);
            if code < 0 {
                return Err(failed("upload", code));
            }
            ffi::av_frame_copy_props(out.as_mut_ptr(), f.as_ptr());
        }
        Ok(out)
    }
}

/// `f`, in planar 4:2:0, with its two chroma planes woven into one: the layout the cards take.
pub fn nv12(f: &frame::Video) -> frame::Video {
    let (w, h) = (f.width() as usize, f.height() as usize);
    let mut out = frame::Video::new(Pixel::NV12, f.width(), f.height());
    let (from, to) = (f.stride(0), out.stride(0));
    for (line, over) in f.data(0).chunks(from).zip(out.data_mut(0).chunks_mut(to)).take(h) {
        over[..w].copy_from_slice(&line[..w]);
    }
    let (half, u, v, to) = (w.div_ceil(2), f.stride(1), f.stride(2), out.stride(1));
    let lines = f.data(1).chunks(u).zip(f.data(2).chunks(v)).zip(out.data_mut(1).chunks_mut(to)).take(h.div_ceil(2));
    for ((u, v), over) in lines {
        for (pair, (u, v)) in over.chunks_exact_mut(2).zip(u.iter().zip(v)).take(half) {
            pair.copy_from_slice(&[*u, *v]);
        }
    }
    // SAFETY: two frames of ours.
    unsafe { ffi::av_frame_copy_props(out.as_mut_ptr(), f.as_ptr()) };
    out
}

/// Checks that ffmpeg was built with the encoder `name`.
pub fn known(name: &str) -> bool {
    CString::new(name).is_ok_and(|c| {
        // SAFETY: a static description or none.
        let codec = unsafe { ffi::avcodec_find_encoder_by_name(c.as_ptr()) };
        // SAFETY: as above, its name is a static string.
        !codec.is_null() && unsafe { CStr::from_ptr((*codec).name) }.to_bytes() == name.as_bytes()
    })
}
