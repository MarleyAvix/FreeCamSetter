//! Aperçu vidéo en direct via Media Foundation, dans un thread séparé.
//! Les réglages, eux, passent par DirectShow (camera.rs) : Windows permet
//! de modifier les réglages d'une caméra pendant qu'elle filme.

use eframe::egui::{Color32, ColorImage};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::core::{GUID, Interface, PWSTR};

#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub codec: String,
    index: u32,
}

impl Format {
    pub fn label(&self) -> String {
        format!("{}×{} · {} ips", self.width, self.height, fmt_fps(self.fps))
    }
}

pub fn fmt_fps(fps: f32) -> String {
    if (fps - fps.round()).abs() < 0.05 {
        format!("{}", fps.round() as i32)
    } else {
        format!("{:.2}", fps).replace('.', ",")
    }
}

/// Image prête à envoyer à la carte graphique, partagée sans copie.
pub type Frame = Arc<ColorImage>;

#[derive(Default)]
struct Shared {
    frame: Mutex<Option<Frame>>,
    formats: Mutex<Vec<Format>>,
    current: Mutex<Option<Format>>,
    error: Mutex<Option<String>>,
    stats: Mutex<(f32, f32)>, // (ips mesurés, ms de traitement)
    stop: AtomicBool,
}

pub struct Capture {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// `symlink` : chemin du périphérique (le même que DirectShow).
    /// `wanted` : format demandé (largeur, hauteur, ips), sinon le meilleur ≤ 1080p.
    pub fn start(
        symlink: String,
        wanted: Option<(u32, u32, f32)>,
        repaint: impl Fn() + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let sh = shared.clone();
        let thread = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                *sh.error.lock().unwrap() = Some(format!("Media Foundation indisponible ({e})"));
                return;
            }
            if let Err(msg) = run(&sh, &symlink, wanted, &repaint) {
                *sh.error.lock().unwrap() = Some(msg);
                repaint();
            }
            let _ = MFShutdown();
            CoUninitialize();
        });
        Self {
            shared,
            thread: Some(thread),
        }
    }

    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.frame.lock().unwrap().take()
    }
    pub fn formats(&self) -> Vec<Format> {
        self.shared.formats.lock().unwrap().clone()
    }
    pub fn current(&self) -> Option<Format> {
        self.shared.current.lock().unwrap().clone()
    }
    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().unwrap().clone()
    }
    pub fn stats(&self) -> (f32, f32) {
        *self.shared.stats.lock().unwrap()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn codec_name(g: &GUID) -> String {
    let known = [
        (MFVideoFormat_MJPG, "MJPEG"),
        (MFVideoFormat_NV12, "NV12"),
        (MFVideoFormat_YUY2, "YUY2"),
        (MFVideoFormat_H264, "H.264"),
        (MFVideoFormat_RGB24, "RGB24"),
        (MFVideoFormat_RGB32, "RGB32"),
    ];
    known
        .iter()
        .find(|(k, _)| k == g)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| "?".into())
}

unsafe fn get_string(a: &IMFActivate, key: &GUID) -> Option<String> {
    let mut p = PWSTR::null();
    let mut len = 0u32;
    unsafe {
        a.GetAllocatedString(key, &mut p, &mut len).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn instance_key(path: &str) -> String {
    let p = path.to_lowercase();
    match p.rfind("#{") {
        Some(i) => p[..i].to_string(),
        None => p,
    }
}

unsafe fn find_device(symlink: &str) -> Result<IMFActivate, String> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(|e| e.to_string())?;
        let attrs = attrs.unwrap();
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .map_err(|e| e.to_string())?;
        let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut list, &mut count).map_err(|e| e.to_string())?;
        let mut found = None;
        // DirectShow et Media Foundation donnent le même chemin d'instance,
        // mais avec une classe d'interface différente à la fin (#{...}\global).
        let wanted = instance_key(symlink);
        for i in 0..count as usize {
            let item = (*list.add(i)).take();
            if let Some(a) = item
                && found.is_none()
                && get_string(&a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)
                    .map(|s| instance_key(&s) == wanted)
                    .unwrap_or(false)
            {
                found = Some(a);
            }
        }
        if !list.is_null() {
            CoTaskMemFree(Some(list as *const _));
        }
        found
            .ok_or_else(|| "Aperçu indisponible pour cette caméra (caméra virtuelle ?)".to_string())
    }
}

unsafe fn run(
    sh: &Shared,
    symlink: &str,
    wanted: Option<(u32, u32, f32)>,
    repaint: &dyn Fn(),
) -> Result<(), String> {
    unsafe {
        let act = find_device(symlink)?;
        let source: IMFMediaSource = act
            .ActivateObject()
            .map_err(|_| "La caméra est déjà utilisée par une autre application.".to_string())?;

        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2).map_err(|e| e.to_string())?;
        let attrs = attrs.unwrap();
        let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
        let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
        let reader =
            MFCreateSourceReaderFromMediaSource(&source, &attrs).map_err(|e| e.to_string())?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

        // Formats proposés par la caméra
        let mut formats: Vec<Format> = Vec::new();
        let mut i = 0;
        while let Ok(t) = reader.GetNativeMediaType(stream, i) {
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            let rate = t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            let (w, h) = ((size >> 32) as u32, size as u32);
            let (num, den) = ((rate >> 32) as f32, (rate as u32).max(1) as f32);
            let codec = t
                .GetGUID(&MF_MT_SUBTYPE)
                .map(|g| codec_name(&g))
                .unwrap_or_default();
            let fmt = Format {
                width: w,
                height: h,
                fps: num / den,
                codec,
                index: i,
            };
            if w > 0
                && !formats
                    .iter()
                    .any(|f| f.width == w && f.height == h && (f.fps - fmt.fps).abs() < 0.5)
            {
                formats.push(fmt);
            }
            i += 1;
        }
        formats.sort_by(|a, b| {
            (b.width * b.height)
                .cmp(&(a.width * a.height))
                .then(b.fps.total_cmp(&a.fps))
        });
        *sh.formats.lock().unwrap() = formats.clone();

        let chosen = wanted
            .and_then(|(w, h, fps)| {
                formats
                    .iter()
                    .find(|f| f.width == w && f.height == h && (f.fps - fps).abs() < 0.5)
            })
            .or_else(|| {
                formats
                    .iter()
                    .find(|f| f.width * f.height <= 1920 * 1080 && f.fps >= 24.0)
            })
            .or(formats.first())
            .cloned();

        if let Some(f) = &chosen
            && let Ok(native) = reader.GetNativeMediaType(stream, f.index)
        {
            let _ = reader.SetCurrentMediaType(stream, None, &native);
        }
        let cur_native = reader
            .GetCurrentMediaType(stream)
            .map_err(|e| e.to_string())?;
        let size = cur_native.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
        let (w, h) = ((size >> 32) as usize, size as u32 as usize);

        let out = MFCreateMediaType().map_err(|e| e.to_string())?;
        out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|e| e.to_string())?;
        out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(|e| e.to_string())?;
        let _ = out.SetUINT64(&MF_MT_FRAME_SIZE, size);
        reader
            .SetCurrentMediaType(stream, None, &out)
            .map_err(|e| format!("Format vidéo non pris en charge ({e})"))?;
        let cur = reader
            .GetCurrentMediaType(stream)
            .map_err(|e| e.to_string())?;
        let default_stride = cur
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32)
            .unwrap_or(w as i32 * 4);

        *sh.current.lock().unwrap() = chosen.or_else(|| {
            Some(Format {
                width: w as u32,
                height: h as u32,
                fps: 0.0,
                codec: String::new(),
                index: 0,
            })
        });

        // Petite réserve d'images réutilisées : évite d'allouer ~8 Mo par image.
        let mut pool: Vec<Frame> = Vec::new();
        let mut last = Instant::now();
        let mut fps_avg = 0.0f32;
        let mut ms_avg = 0.0f32;
        while !sh.stop.load(Ordering::Relaxed) {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            reader
                .ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                .map_err(|_| {
                    "La caméra a cessé d'envoyer des images (débranchée ou utilisée ailleurs)."
                        .to_string()
                })?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let t0 = Instant::now();
            let Ok(buf) = sample.ConvertToContiguousBuffer() else {
                continue;
            };
            let mut frame = match pool.iter().position(|f| Arc::strong_count(f) == 1) {
                Some(i) => pool.swap_remove(i),
                None => Arc::new(ColorImage::new([w, h], Color32::BLACK)),
            };
            if pool.len() > 3 {
                pool.truncate(3);
            }
            let img = Arc::get_mut(&mut frame).expect("image non partagée");
            if img.size != [w, h] {
                *img = ColorImage::new([w, h], Color32::BLACK);
            }
            let rgba = &mut img.pixels;

            let mut copied = false;
            if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
                let mut p: *mut u8 = std::ptr::null_mut();
                let mut pitch = 0i32;
                if b2.Lock2D(&mut p, &mut pitch).is_ok() {
                    copy_bgra(p, pitch as isize, w, h, rgba);
                    let _ = b2.Unlock2D();
                    copied = true;
                }
            }
            if !copied {
                let mut p: *mut u8 = std::ptr::null_mut();
                let mut len = 0u32;
                if buf.Lock(&mut p, None, Some(&mut len)).is_ok() {
                    let s = default_stride as isize;
                    let needed = s.unsigned_abs() * h;
                    if (len as usize) >= needed {
                        let start = if s < 0 {
                            p.offset(-s * (h as isize - 1))
                        } else {
                            p
                        };
                        copy_bgra(start, s, w, h, rgba);
                    }
                    let _ = buf.Unlock();
                }
            }

            let dt = last.elapsed().as_secs_f32();
            last = Instant::now();
            if dt > 0.0 {
                let inst = 1.0 / dt;
                fps_avg = if fps_avg == 0.0 {
                    inst
                } else {
                    fps_avg * 0.9 + inst * 0.1
                };
            }
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            ms_avg = if ms_avg == 0.0 {
                ms
            } else {
                ms_avg * 0.9 + ms * 0.1
            };
            *sh.stats.lock().unwrap() = (fps_avg, ms_avg);
            pool.push(frame.clone());
            *sh.frame.lock().unwrap() = Some(frame);
            repaint();
        }
        let _ = source.Shutdown();
        Ok(())
    }
}

/// Copie une image BGRA (ligne 0 = haut, `pitch` en octets, éventuellement négatif).
unsafe fn copy_bgra(scan0: *const u8, pitch: isize, w: usize, h: usize, out: &mut [Color32]) {
    for y in 0..h {
        let row = unsafe { std::slice::from_raw_parts(scan0.offset(pitch * y as isize), w * 4) };
        let dst = &mut out[y * w..(y + 1) * w];
        for (d, s) in dst.iter_mut().zip(row.chunks_exact(4)) {
            *d = Color32::from_rgb(s[2], s[1], s[0]);
        }
    }
}
