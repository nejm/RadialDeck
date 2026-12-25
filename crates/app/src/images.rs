//! Icons that come from files: programs, browsers, and `.ico` or `.png` pictures. They load on
//! their own thread, because the shell or a slow disk can take a while.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};

use radialdeck_core::Direction;
use radialdeck_core::config::{Action, Browser, Config, Content};
use windows::Win32::Foundation::{GENERIC_READ, HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Interface, Result};

use crate::actions::browser;
use crate::actions::system::{expand, find_on_path};
use crate::messages;
use crate::render::icons;

/// Enough for the largest icon, 24 px, at 400% scaling.
const SIZE_PX: u32 = 96;

/// Premultiplied BGRA pixels.
pub struct Image {
    /// Unique, to recognise the picture once it is on the graphics device.
    pub id: usize,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// By [`key`].
pub type Images = HashMap<String, Image>;

pub struct Loaded {
    pub images: Images,
    pub failures: Vec<Failure>,
}

pub struct Failure {
    pub label: String,
    pub reason: String,
    /// The config names this icon, so the user expects to see it.
    pub is_configured: bool,
}

struct Request {
    key: String,
    label: String,
    source: Source,
    is_configured: bool,
}

pub enum Source {
    /// An `icon` value, relative to the config's folder.
    Icon(PathBuf),
    /// Whatever Explorer shows for this program.
    Program(String),
    Browser(Browser),
}

/// Names the picture of an entry. `None` if it has a built-in icon.
pub fn key<'a>(icon: Option<&'a str>, action: Option<&'a Action>) -> Option<Cow<'a, str>> {
    match (icon, action) {
        (Some(icon), _) if icons::is_built_in(icon) => None,
        (Some(icon), _) => Some(icon.into()),
        (None, Some(Action::Program(program))) => Some(program.path.as_str().into()),
        (None, Some(Action::Browser(action))) => Some(match &action.exe {
            Some(exe) => exe.as_str().into(),
            None => format!("browser:{}", action.browser.key()).into(),
        }),
        _ => None,
    }
}

/// Loads every picture the menu needs, then posts `IMAGES_READY`.
pub fn load(config: &Config, folder: &Path, window: HWND) -> Receiver<Loaded> {
    let requests = requests(config, folder);
    let window = window.0 as usize;
    let (sender, receiver) = channel();
    let work = move || {
        let loaded = with_com(|| load_all(requests));
        // Fails if a newer load replaced this one.
        if sender.send(loaded).is_ok() {
            // SAFETY: posting carries no pointers, and fails cleanly if the window is gone.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window as *mut _)),
                    messages::IMAGES_READY,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    };
    // Without the thread, the built-in icons stay.
    let _ = std::thread::Builder::new().name("icons".into()).spawn(work);
    receiver
}

/// Loads one picture now, on a thread that does not use COM otherwise.
pub fn load_alone(source: Source) -> std::result::Result<Image, String> {
    let mut loaded = with_com(|| {
        load_all(vec![Request {
            key: String::new(),
            label: String::new(),
            source,
            is_configured: true,
        }])
    });
    match loaded.failures.pop() {
        Some(failure) => Err(failure.reason),
        None => loaded.images.remove("").ok_or_else(String::new),
    }
}

/// `body` must release every interface before it returns.
fn with_com<R>(body: impl FnOnce() -> R) -> R {
    // SAFETY: paired with CoUninitialize below, on the same thread.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = body();
    if com.is_ok() {
        // SAFETY: balances the call above.
        unsafe { CoUninitialize() };
    }
    result
}

fn requests(config: &Config, folder: &Path) -> Vec<Request> {
    let mut requests: Vec<Request> = Vec::new();
    let mut add = |label: &str, icon: Option<&str>, action: Option<&Action>| {
        let Some(key) = key(icon, action) else {
            return;
        };
        if requests.iter().any(|request| request.key == key) {
            return;
        }
        let source = match (icon, action) {
            (Some(icon), _) => Source::Icon(folder.join(expand(icon))),
            (None, Some(Action::Browser(action))) if action.exe.is_none() => {
                Source::Browser(action.browser)
            }
            _ => Source::Program(expand(&key)),
        };
        requests.push(Request {
            key: key.into_owned(),
            label: label.to_owned(),
            source,
            is_configured: icon.is_some(),
        });
    };
    for direction in Direction::ALL {
        let Some(entry) = config.menu.get(direction) else {
            continue;
        };
        let icon = entry.icon.as_deref();
        match &entry.content {
            Content::Action(action) => add(&entry.label, icon, Some(action)),
            Content::Group(items) => {
                add(&entry.label, icon, None);
                for item in items {
                    add(&item.label, item.icon.as_deref(), Some(&item.action));
                }
            }
        }
    }
    requests
}

fn load_all(requests: Vec<Request>) -> Loaded {
    let mut loaded = Loaded {
        images: Images::new(),
        failures: Vec::new(),
    };
    if requests.is_empty() {
        return loaded;
    }
    // SAFETY: COM is initialized on this thread.
    let wic: Result<IWICImagingFactory> =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) };
    for request in requests {
        let image = match &wic {
            Ok(wic) => load_one(wic, &request.source),
            Err(error) => Err(error.message()),
        };
        match image {
            Ok(image) => {
                loaded.images.insert(request.key, image);
            }
            Err(reason) => loaded.failures.push(Failure {
                label: request.label,
                reason,
                is_configured: request.is_configured,
            }),
        }
    }
    loaded
}

fn load_one(wic: &IWICImagingFactory, source: &Source) -> std::result::Result<Image, String> {
    let image = match source {
        Source::Icon(path) => {
            let is = |wanted| {
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(wanted))
            };
            if !path.is_file() {
                return Err(format!("Icon not found: {}", path.display()));
            }
            if is("ico") || is("png") {
                picture(wic, path)
            } else {
                shell_icon(wic, &path.to_string_lossy())
            }
        }
        Source::Program(path) => {
            let found = if Path::new(path).components().count() == 1 {
                find_on_path(path)
            } else {
                None
            };
            shell_icon(
                wic,
                &found.map_or(path.into(), |p| p.to_string_lossy().into_owned()),
            )
        }
        Source::Browser(browser) => {
            let exe = browser::installed(*browser)
                .ok_or_else(|| format!("{} is not installed", browser.name()))?;
            shell_icon(wic, &exe.to_string_lossy())
        }
    };
    image.map_err(|error| error.message())
}

/// The icon Explorer shows for a file, a shortcut or a packaged app.
/// Its colors are not premultiplied.
fn shell_icon(wic: &IWICImagingFactory, path: &str) -> Result<Image> {
    let size = SIZE {
        cx: SIZE_PX as i32,
        cy: SIZE_PX as i32,
    };
    // SAFETY: valid strings; the bitmap is ours to delete, once WIC has copied it.
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let bitmap = item.GetImage(size, SIIGBF_ICONONLY)?;
        let copy = wic.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapUseAlpha);
        let _ = DeleteObject(bitmap.into());
        read(wic, &copy?.cast()?)
    }
}

/// An `.ico` or `.png` file. Icons hold several sizes: takes the best one.
fn picture(wic: &IWICImagingFactory, path: &Path) -> Result<Image> {
    // SAFETY: valid strings and out pointers.
    unsafe {
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(path.as_os_str()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let mut best: Option<(u32, IWICBitmapFrameDecode)> = None;
        for index in 0..decoder.GetFrameCount()? {
            let frame = decoder.GetFrame(index)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;
            let is_better = best.as_ref().is_none_or(|(best, _)| {
                // The smallest that is large enough, or else the largest.
                if *best >= SIZE_PX {
                    (SIZE_PX..*best).contains(&width)
                } else {
                    width > *best
                }
            });
            if is_better {
                best = Some((width, frame));
            }
        }
        let (_, frame) = best.ok_or_else(windows::core::Error::empty)?;
        read(wic, &frame.cast()?)
    }
}

/// Converts to premultiplied BGRA, no larger than needed.
fn read(wic: &IWICImagingFactory, source: &IWICBitmapSource) -> Result<Image> {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let (mut width, mut height) = (0, 0);
    // SAFETY: valid out pointers, and the buffer holds height rows of stride bytes.
    unsafe {
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.GetSize(&mut width, &mut height)?;
        let mut source: IWICBitmapSource = converter.cast()?;
        let longest = width.max(height);
        if longest > SIZE_PX {
            let fit = |length: u32| (length * SIZE_PX / longest).max(1);
            (width, height) = (fit(width), fit(height));
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&source, width, height, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        let stride = width * 4;
        let mut pixels = vec![0; (stride * height) as usize];
        source.CopyPixels(std::ptr::null(), stride, &mut pixels)?;
        Ok(Image {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use radialdeck_core::config::parse;

    #[test]
    fn finds_what_to_load() {
        let config = parse(
            r#"{"menu":{
                "up":{"label":"A","icon":"pics\\a.png","items":[
                    {"label":"B","action":{"type":"program","path":"notepad.exe"}},
                    {"label":"C","action":{"type":"program","path":"notepad.exe"}},
                    {"label":"D","icon":"star","action":{"type":"program","path":"x.exe"}},
                    {"label":"E","action":{"type":"folder","path":"C:\\"}}]},
                "down":{"label":"F","action":{"type":"browser","browser":"brave","profile":"Default"}}
            }}"#,
        )
        .unwrap();
        let requests = requests(&config, Path::new(r"C:\config"));
        let keys: Vec<_> = requests.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, [r"pics\a.png", "notepad.exe", "browser:brave"]);
        assert!(
            matches!(&requests[0].source, Source::Icon(p) if p == Path::new(r"C:\config\pics\a.png"))
        );
        assert!(requests[0].is_configured && !requests[1].is_configured);
    }

    #[test]
    fn loads_program_and_ico_pictures() {
        let request = |key: &str, source| Request {
            key: key.into(),
            label: key.into(),
            source,
            is_configured: true,
        };
        let ico = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/app.ico");
        let load = move || {
            // SAFETY: this thread ends right after.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
            load_all(vec![
                request("exe", Source::Program("cmd.exe".into())),
                request("ico", Source::Icon(ico)),
                request("none", Source::Icon(r"C:\no such.png".into())),
            ])
        };
        let loaded = std::thread::spawn(load).join().unwrap();
        for key in ["exe", "ico"] {
            let image = &loaded.images[key];
            assert!(image.width <= SIZE_PX && image.height <= SIZE_PX);
            assert!(
                image.pixels.chunks(4).any(|p| p[3] == 255),
                "{key} is visible"
            );
            // Premultiplied: no color is stronger than its alpha.
            assert!(
                image
                    .pixels
                    .chunks(4)
                    .all(|p| p[..3].iter().all(|c| *c <= p[3])),
                "{key}"
            );
        }
        assert_eq!(loaded.failures.len(), 1);
        assert_eq!(loaded.failures[0].reason, r"Icon not found: C:\no such.png");
    }
}
