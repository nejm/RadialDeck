//! The settings page: a few local files and calls, served to the user's browser.
//!
//! The config decides which programs run, so other websites and other computers must not reach
//! it. The server only listens on this computer, every address starts with a random key, and
//! requests made under another host name are refused.

mod dialog;
mod http;

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use radialdeck_core::config::{self, Browser, ConfigError};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::actions::system::{expand, readable};
use crate::actions::{self, browser};
use crate::config_file::{self, SaveError};
use crate::images::{self, Image, Source};
use crate::render::icons;
use crate::{log, messages};
use dialog::Pick;
use http::{Request, Response};

const PAGE: &str = include_str!("../../assets/settings/index.html");
const STYLE: &str = include_str!("../../assets/settings/style.css");
const SCRIPT: &str = include_str!("../../assets/settings/script.js");

struct Server {
    config: PathBuf,
    /// The app's window, as a number so that threads can share it.
    window: usize,
    host: String,
    /// Starts every address: `/<key>/`.
    key: String,
    /// Held while a file dialog is open.
    dialog: Mutex<()>,
}

/// Serves the page until the app ends. Returns its address.
pub fn start(config: &Path, window: HWND) -> Result<String, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| readable(&e))?;
    let port = listener.local_addr().map_err(|e| readable(&e))?.port();
    let server = Arc::new(Server {
        config: config.to_owned(),
        window: window.0 as usize,
        host: format!("127.0.0.1:{port}"),
        key: random_key()?,
        dialog: Mutex::new(()),
    });
    let url = format!("http://{}/{}/", server.host, server.key);
    std::thread::Builder::new()
        .name("settings".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // Out of sockets: do not spin.
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                };
                let server = server.clone();
                // Browsers open connections ahead of time and leave them idle, so each one
                // needs its own thread.
                let _ = std::thread::Builder::new()
                    .name("settings request".into())
                    .spawn(move || server.serve(stream));
            }
        })
        .map_err(|e| readable(&e))?;
    Ok(url)
}

fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    // SAFETY: the binding passes the buffer with its length.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|error| error.message())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

impl Server {
    fn serve(&self, mut stream: TcpStream) {
        let response = match http::read(&mut stream) {
            Ok(Some(request)) => self.answer(&request),
            Ok(None) => Response::status(400),
            // Closed or idle.
            Err(_) => return,
        };
        let _ = response.write(&mut stream);
    }

    fn answer(&self, request: &Request) -> Response {
        let path = request
            .path
            .strip_prefix('/')
            .and_then(|path| path.strip_prefix(self.key.as_str()))
            .and_then(|path| path.strip_prefix('/'));
        let Some(path) = path.filter(|_| request.host == self.host) else {
            return Response::status(403);
        };
        match (request.method.as_str(), path) {
            ("GET", "") => Response::new("text/html; charset=utf-8", PAGE),
            ("GET", "style.css") => Response::new("text/css; charset=utf-8", STYLE),
            ("GET", "script.js") => Response::new("text/javascript; charset=utf-8", SCRIPT),
            ("GET", "state") => self.state(),
            ("GET", "picture") => self.picture(request),
            ("POST", "save") => self.save(request),
            ("POST", "browse") => self.browse(request),
            ("POST", "edit") => match actions::edit(&self.config) {
                Ok(()) => Response::json(200, &json!({})),
                Err(reason) => failure(&reason),
            },
            _ => Response::status(404),
        }
    }

    /// Everything the page needs to start.
    fn state(&self) -> Response {
        let text = match std::fs::read_to_string(&self.config) {
            Ok(text) => text,
            Err(error) => return failure(&readable(&error)),
        };
        let error = config::parse(&text).err().map(|error| error.to_string());
        let icons: serde_json::Map<_, _> = icons::ICONS
            .iter()
            .map(|&(name, svg)| (name.to_owned(), Value::from(svg)))
            .collect();
        let browsers: Vec<_> = Browser::ALL
            .into_iter()
            .map(|browser| {
                json!({
                    "key": browser.key(),
                    "name": browser.name(),
                    "installed": browser::installed(browser).is_some(),
                })
            })
            .collect();
        let profiles: Vec<_> = browser::installed_profiles()
            .into_iter()
            .map(|profile| {
                json!({
                    "browser": profile.browser.key(),
                    "folder": profile.folder,
                    "name": profile.name,
                })
            })
            .collect();
        Response::json(
            200,
            &json!({
                "path": self.config.to_string_lossy(),
                "text": text,
                "error": error,
                "icons": icons,
                "browsers": browsers,
                "profiles": profiles,
            }),
        )
    }

    /// The picture of an `icon`, a `program` or a `browser`.
    fn picture(&self, request: &Request) -> Response {
        let source = if let Some(icon) = request.query("icon") {
            let folder = self.config.parent().unwrap_or(Path::new("."));
            Source::Icon(folder.join(expand(&icon)))
        } else if let Some(program) = request.query("program") {
            Source::Program(expand(&program))
        } else {
            let key = request.query("browser");
            let known = Browser::ALL
                .into_iter()
                .find(|b| Some(b.key()) == key.as_deref());
            match known {
                Some(browser) => Source::Browser(browser),
                None => return Response::status(400),
            }
        };
        match images::load_alone(source) {
            Ok(image) => Response::new("image/bmp", bitmap_file(&image)),
            Err(_) => Response::status(404),
        }
    }

    /// Expects `text`, the new config, and `base`, the one it was made from. Without `base`,
    /// changes made elsewhere are overwritten.
    fn save(&self, request: &Request) -> Response {
        let Some(body) = request.json() else {
            return Response::status(400);
        };
        let Some(text) = body["text"].as_str() else {
            return Response::status(400);
        };
        match config_file::save(&self.config, body["base"].as_str(), text) {
            Ok(()) => {
                log::write("config saved from the settings page");
                // In case the folder is not being watched.
                // SAFETY: posting carries no pointers.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(self.window as *mut _)),
                        messages::CONFIG_CHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
                Response::json(200, &json!({}))
            }
            Err(SaveError::Changed) => Response::json(409, &json!({})),
            Err(SaveError::Refused(ConfigError::Invalid { path, message })) => {
                Response::json(422, &json!({ "path": path, "message": message }))
            }
            Err(SaveError::Refused(error)) => {
                Response::json(422, &json!({ "path": "", "message": error.to_string() }))
            }
            Err(SaveError::Io(reason)) => failure(&reason),
        }
    }

    /// Lets the user choose a file or a folder. `path` is null if they cancel.
    fn browse(&self, request: &Request) -> Response {
        let body = request.json().unwrap_or_default();
        let pick = match body["kind"].as_str() {
            Some("folder") => Pick::Folder,
            Some("program") => Pick::Program,
            Some("picture") => Pick::Picture,
            _ => return Response::status(400),
        };
        let Ok(_open) = self.dialog.try_lock() else {
            return failure("Another file window is already open.");
        };
        let start = expand(body["start"].as_str().unwrap_or_default());
        match dialog::show(pick, Path::new(&start)) {
            Ok(path) => Response::json(200, &json!({ "path": path })),
            Err(error) => failure(&error.message()),
        }
    }
}

fn failure(reason: &str) -> Response {
    Response::json(500, &json!({ "message": reason }))
}

/// A `.bmp` file with transparency, which needs the version 4 header.
fn bitmap_file(image: &Image) -> Vec<u8> {
    const FILE_HEADER: u32 = 14;
    const HEADER: u32 = 108;
    const BITFIELDS: u32 = 3;
    let size = image.pixels.len() as u32;
    let mut file = Vec::with_capacity((FILE_HEADER + HEADER + size) as usize);
    let mut put = |value: u32| file.extend(value.to_le_bytes());
    // "BM" and the first half of the file size share four bytes: shifted out below.
    put(u32::from_le_bytes([0, 0, b'B', b'M']));
    put(FILE_HEADER + HEADER + size);
    put(0);
    put(FILE_HEADER + HEADER);
    put(HEADER);
    put(image.width);
    // Negative: the first row is at the top.
    put((image.height as i32).wrapping_neg() as u32);
    put(1 | 32 << 16);
    put(BITFIELDS);
    put(size);
    for _ in 0..4 {
        put(0);
    }
    // Red, green, blue and alpha masks, then the "sRGB" color space.
    for mask in [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        put(mask);
    }
    put(0x7352_4742);
    for _ in 0..12 {
        put(0);
    }
    file.drain(..2);
    for pixel in image.pixels.as_chunks::<4>().0 {
        let alpha = u32::from(pixel[3]);
        let straight = |c: u8| {
            (u32::from(c) * 255)
                .checked_div(alpha)
                .unwrap_or(0)
                .min(255) as u8
        };
        file.extend([
            straight(pixel[0]),
            straight(pixel[1]),
            straight(pixel[2]),
            pixel[3],
        ]);
    }
    file
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    fn temporary_config(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("radialdeck-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("config.json");
        std::fs::write(&path, config::first_run(&browser::installed_profiles())).unwrap();
        path
    }

    fn send(host: &str, method: &str, path: &str, sent_host: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(host).unwrap();
        let length = body.len();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {sent_host}\r\nContent-Length: {length}\r\n\r\n{body}"
        )
        .unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        (head[9..12].parse().unwrap(), body.to_owned())
    }

    #[test]
    fn serves_only_its_own_page() {
        let path = temporary_config("server");
        let url = start(&path, HWND::default()).unwrap();
        let (host, key) = url["http://".len()..].split_once('/').unwrap();
        let at = |name: &str| format!("/{key}{name}");
        assert_eq!(send(host, "GET", &at(""), host, "").0, 200);
        assert_eq!(send(host, "GET", "/", host, "").0, 403);
        assert_eq!(send(host, "GET", "/00/state", host, "").0, 403);
        assert_eq!(send(host, "GET", &at("state"), "evil.test", "").0, 403);
        assert_eq!(send(host, "GET", &at("nothing"), host, "").0, 404);
        let picture = at("picture?program=%25WINDIR%25%5CSystem32%5Cnotepad.exe");
        let (status, body) = send(host, "GET", &picture, host, "");
        assert!(status == 200 && body.starts_with("BM"));

        let base = std::fs::read_to_string(&path).unwrap();
        let save = |base: &str, text: &str| {
            let body = json!({ "base": base, "text": text }).to_string();
            send(host, "POST", &at("save"), host, &body)
        };
        let (status, body) = save(&base, r#"{"menu":{"up":{"label":"","items":[]}}}"#);
        assert!(status == 422 && body.contains("menu.up.label"), "{body}");
        assert_eq!(save("old", "{}").0, 409);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), base);
        assert_eq!(save(&base, "{}").0, 200);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn writes_transparent_bitmaps() {
        let file = bitmap_file(&Image {
            id: 0,
            width: 2,
            height: 1,
            pixels: vec![64, 0, 128, 128, 0, 0, 0, 0],
        });
        assert_eq!(file.len(), 14 + 108 + 8);
        assert_eq!(&file[..6], [b'B', b'M', 130, 0, 0, 0]);
        assert_eq!(file[10], 122);
        assert_eq!(&file[122..], [127, 0, 255, 128, 0, 0, 0, 0]);
    }

    /// Serves the page on a temporary config, without the rest of the app:
    /// `cargo test -p radialdeck settings_page_alone -- --ignored --nocapture`
    #[test]
    #[ignore = "runs until stopped"]
    fn settings_page_alone() {
        let path = temporary_config("page");
        println!("{}", path.display());
        println!("{}", start(&path, HWND::default()).unwrap());
        loop {
            std::thread::park();
        }
    }
}
