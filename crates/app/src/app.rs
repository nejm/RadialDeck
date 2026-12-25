//! Ties everything together on the UI thread: receives the window's messages and owns the
//! config, the wheel, the tray icon and the other threads.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

use radialdeck_core::config::{Config, Content, Item};
use radialdeck_core::interaction::Target;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::actions::system::readable;
use crate::actions::{self, Job};
use crate::config_file::{self, ConfigFile, Reading};
use crate::config_watch::ConfigWatch;
use crate::images::{self, Loaded};
use crate::input::hooks::{self, HookThread, POINTER_POSTED};
use crate::overlay::Overlay;
use crate::tray::{self, Checked, Command, Tray};
use crate::{Options, log, messages, settings, startup};

pub const CLASS: PCWSTR = w!("RadialDeckOverlay");

const RELOAD_TIMER: usize = 1;
const RELOAD_DELAY_MS: u32 = 300;
/// How often to retry a file that is locked or missing, before giving up.
const RELOAD_RETRIES: u32 = 10;

struct App {
    window: HWND,
    config: Config,
    file: ConfigFile,
    /// The `--config` option.
    other_config: Option<PathBuf>,
    failed_reads: u32,
    paused: bool,
    overlay: Overlay,
    /// `None` while paused.
    hooks: Option<HookThread>,
    _watch: Option<ConfigWatch>,
    jobs: Sender<Job>,
    tray: Tray,
    /// Icons being loaded from files.
    images: Receiver<Loaded>,
    /// Address of the settings page, once it has been asked for.
    settings: Option<String>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Builds the app. The returned thread ends after [`shut_down`].
pub fn start(options: Options) -> Result<JoinHandle<()>> {
    let window = create_window()?;
    let tray = Tray::add(window);
    let notifier = tray.notifier();

    let other_config = options.config.clone();
    let mut file = ConfigFile::new(other_config.clone());
    match file.create_if_missing() {
        Ok(true) => log::write("config created"),
        Ok(false) => {}
        Err(error) => notifier.error("Config not created", &readable(&error)),
    }
    let config = match file.read() {
        Reading::Loaded(config) => {
            // Only a valid config says what the user wants.
            let enabled = config.start_with_windows;
            if let Err(reason) = startup::follow(enabled, other_config.as_deref()) {
                notifier.error("Start with Windows", &reason);
            }
            *config
        }
        Reading::Invalid(reason) => {
            notifier.error("Config not loaded", &reason);
            config_file::built_in()
        }
        Reading::Unavailable(error) => {
            notifier.error("Config not loaded", &readable(&error));
            config_file::built_in()
        }
        Reading::Unchanged => config_file::built_in(),
    };
    let watch = ConfigWatch::start(file.folder(), window)
        .inspect_err(|error| notifier.error("Config changes are not followed", &error.message()))
        .ok();

    let overlay = Overlay::new(window, options, &config)?;
    let (jobs, worker) = actions::start(notifier);
    let hooks = HookThread::start(window, config.triggers)?;
    let images = images::load(&config, file.folder(), window);
    APP.set(Some(App {
        window,
        config,
        file,
        other_config,
        failed_reads: 0,
        paused: false,
        overlay,
        hooks: Some(hooks),
        _watch: watch,
        jobs,
        tray,
        images,
        settings: None,
    }));
    Ok(worker)
}

/// Removes the hooks and the tray icon, and stops the threads.
pub fn shut_down() {
    drop(APP.take());
}

impl App {
    fn commit(&mut self, at: (i32, i32)) {
        if let Some(item) = self.overlay.commit(at).and_then(|t| self.item(t)) {
            let _ = self.jobs.send(Job::Run(item));
        }
    }

    /// The label and action behind a target.
    fn item(&self, target: Target) -> Option<Item> {
        match target {
            Target::Main(direction) => {
                let entry = self.config.menu.get(direction)?;
                match &entry.content {
                    Content::Action(action) => Some(Item {
                        label: entry.label.clone(),
                        icon: entry.icon.clone(),
                        action: action.clone(),
                    }),
                    Content::Group(_) => None,
                }
            }
            Target::Submenu(group, index) => match &self.config.menu.get(group)?.content {
                Content::Group(items) => items.get(index).cloned(),
                Content::Action(_) => None,
            },
        }
    }

    /// Closes the wheel without running anything, on a system event.
    fn abort(&mut self) {
        if self.overlay.close()
            && let Some(hooks) = &self.hooks
        {
            hooks.wheel_closed();
        }
    }

    fn reload(&mut self) {
        let reading = self.file.read();
        if let Reading::Unavailable(error) = &reading {
            self.failed_reads += 1;
            if config_file::is_temporary(error) && self.failed_reads < RELOAD_RETRIES {
                self.reload_soon();
            } else {
                self.failed_reads = 0;
                self.config_error(&readable(error));
            }
            return;
        }
        self.failed_reads = 0;
        match reading {
            Reading::Loaded(config) => {
                self.abort();
                let triggers_changed = config.triggers != self.config.triggers;
                let startup_changed = config.start_with_windows != self.config.start_with_windows;
                self.config = *config;
                if triggers_changed && !self.paused {
                    self.start_hooks();
                }
                if startup_changed {
                    let enabled = self.config.start_with_windows;
                    let done = startup::follow(enabled, self.other_config.as_deref());
                    self.startup_changed(done);
                }
                self.images = images::load(&self.config, self.file.folder(), self.window);
                self.prepare();
                log::write("config reloaded");
            }
            Reading::Invalid(reason) => self.config_error(&reason),
            Reading::Unchanged | Reading::Unavailable(_) => {}
        }
    }

    /// Tells the user when the startup setting has no effect.
    fn startup_changed(&self, done: std::result::Result<(), String>) {
        let problem = match done {
            Err(reason) => reason,
            Ok(()) if self.config.start_with_windows && startup::is_blocked() => {
                "Turned off in Task Manager, under Startup apps. Turn it on there.".into()
            }
            Ok(()) => return,
        };
        self.tray.notifier().error("Start with Windows", &problem);
    }

    fn images_ready(&mut self) -> Result<()> {
        let Ok(loaded) = self.images.try_recv() else {
            return Ok(());
        };
        let mut problems = Vec::new();
        for failure in loaded.failures {
            let problem = format!("{}: {}", failure.label, failure.reason);
            if failure.is_configured {
                problems.push(problem);
            } else {
                // Running the item will tell the user.
                log::write(&format!("no icon for {problem}"));
            }
        }
        if !problems.is_empty() {
            self.tray
                .notifier()
                .error("Icon not loaded", &problems.join("\n"));
        }
        self.overlay.set_images(loaded.images, &self.config)
    }

    /// Makes the next open fast after a change of theme or menu.
    fn prepare(&mut self) {
        if let Err(error) = self.overlay.prepare(&self.config) {
            log::write(&format!("error: {error}"));
        }
    }

    /// Restarts the delay on every change, so one save gives one reload.
    fn reload_soon(&self) {
        // SAFETY: our own window; the timer arrives as WM_TIMER.
        unsafe { SetTimer(Some(self.window), RELOAD_TIMER, RELOAD_DELAY_MS, None) };
    }

    /// The last valid config stays in use.
    fn config_error(&self, reason: &str) {
        self.tray.notifier().error("Config not loaded", reason);
    }

    /// Windows silently drops hooks that answer too late, which can happen around sleep.
    fn renew_hooks(&mut self) {
        self.abort();
        if !self.paused {
            self.start_hooks();
            log::write("hooks renewed");
        }
    }

    fn start_hooks(&mut self) {
        // The old hooks go first: two sets would both answer.
        self.hooks = None;
        match HookThread::start(self.window, self.config.triggers) {
            Ok(hooks) => self.hooks = Some(hooks),
            Err(error) => self
                .tray
                .notifier()
                .error("RadialDeck cannot listen to input", &error.message()),
        }
    }

    /// Starts serving the settings page on first use.
    fn settings_page(&mut self) -> std::result::Result<String, String> {
        if self.settings.is_none() {
            self.settings = Some(settings::start(self.file.path(), self.window)?);
        }
        Ok(self.settings.clone().unwrap_or_default())
    }

    fn run(&mut self, command: Command) {
        match command {
            Command::SetTheme(theme) => {
                self.abort();
                self.config.theme = theme;
                self.prepare();
                if let Err(reason) = self.file.set("theme", theme.key()) {
                    self.tray.notifier().error("Theme not saved", &reason);
                }
            }
            Command::Settings => match self.settings_page() {
                Ok(url) => {
                    let _ = self.jobs.send(Job::Settings(url));
                }
                Err(reason) => self.tray.notifier().error("Settings", &reason),
            },
            Command::EditConfig => {
                let _ = self.jobs.send(Job::Edit(PathBuf::from(self.file.path())));
            }
            Command::Pause => {
                self.abort();
                self.paused = !self.paused;
                if self.paused {
                    self.hooks = None;
                } else {
                    self.start_hooks();
                }
                self.tray.set_paused(self.paused);
                log::write(if self.paused { "paused" } else { "resumed" });
            }
            Command::StartWithWindows => {
                let enabled = !self.config.start_with_windows;
                if let Err(reason) = startup::set(enabled, self.other_config.as_deref()) {
                    self.tray.notifier().error("Start with Windows", &reason);
                    return;
                }
                self.config.start_with_windows = enabled;
                self.startup_changed(Ok(()));
                if let Err(reason) = self.file.set("startWithWindows", enabled) {
                    self.tray.notifier().error("Setting not saved", &reason);
                }
            }
            Command::Quit => {
                // SAFETY: posting carries no pointers.
                let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
        }
    }

    fn handle(&mut self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Result<()> {
        match message {
            messages::WHEEL_OPEN => self.overlay.open(&self.config, hooks::unpack(lparam.0)),
            messages::WHEEL_POINTER => {
                // Cleared before reading the pointer, so a later move is never missed.
                POINTER_POSTED.store(false, Ordering::Release);
                self.overlay.pointer_moved(&self.config)
            }
            messages::WHEEL_COMMIT => {
                self.commit(hooks::unpack(lparam.0));
                Ok(())
            }
            messages::WHEEL_CANCEL => {
                self.overlay.close();
                Ok(())
            }
            messages::CONFIG_CHANGED => {
                self.failed_reads = 0;
                self.reload_soon();
                Ok(())
            }
            WM_TIMER => {
                // SAFETY: our own window and timer.
                let _ = unsafe { KillTimer(Some(self.window), RELOAD_TIMER) };
                self.reload();
                Ok(())
            }
            messages::IMAGES_READY => self.images_ready(),
            WM_POWERBROADCAST => {
                self.renew_hooks();
                Ok(())
            }
            WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_UNLOCK => {
                self.renew_hooks();
                Ok(())
            }
            WM_WTSSESSION_CHANGE => {
                self.overlay.close();
                if let Some(hooks) = &self.hooks {
                    hooks.reset();
                }
                Ok(())
            }
            WM_DISPLAYCHANGE => {
                self.abort();
                Ok(())
            }
            _ => {
                self.tray.restore(self.paused);
                Ok(())
            }
        }
    }
}

fn create_window() -> Result<HWND> {
    // SAFETY: registers a class whose procedure is a static function and creates a window from
    // it on this thread, with valid strings.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            CLASS,
            w!("RadialDeck"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )?;
        if let Err(error) = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) {
            log::write(&format!("error: no session lock notifications: {error}"));
        }
        Ok(window)
    }
}

/// Sent to every top-level window when Explorer starts, which is when tray icons are lost.
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: valid string.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = catch_unwind(AssertUnwindSafe(|| {
        on_message(window, message, wparam, lparam)
    }));
    if let Ok(Some(result)) = handled {
        return result;
    }
    // SAFETY: forwards the untouched arguments.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match message {
        WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
        // The size is set explicitly on every open.
        WM_DPICHANGED => return Some(LRESULT(0)),
        WM_DESTROY => {
            // SAFETY: no pointers involved.
            unsafe { PostQuitMessage(0) };
            return Some(LRESULT(0));
        }
        messages::REPLAY_CLICK => {
            hooks::replay_click(lparam.0 as u32);
            return Some(LRESULT(0));
        }
        messages::TRAY => {
            // The menu runs its own message loop, so the app must not be borrowed meanwhile.
            if let Some(at) = tray::menu_requested(wparam, lparam) {
                let checked = with_app(|app| Checked {
                    theme: app.config.theme,
                    paused: app.paused,
                    start_with_windows: app.config.start_with_windows,
                })?;
                if let Some(command) = tray::show_menu(window, at, &checked) {
                    with_app(|app| app.run(command));
                }
            }
            return Some(LRESULT(0));
        }
        messages::WHEEL_OPEN
        | messages::WHEEL_POINTER
        | messages::WHEEL_COMMIT
        | messages::WHEEL_CANCEL
        | messages::CONFIG_CHANGED
        | messages::IMAGES_READY
        | WM_DISPLAYCHANGE => {}
        WM_TIMER if wparam.0 == RELOAD_TIMER => {}
        WM_WTSSESSION_CHANGE
            if [WTS_SESSION_LOCK, WTS_SESSION_UNLOCK].contains(&(wparam.0 as u32)) => {}
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC => {}
        _ if message == taskbar_created() => {}
        _ => return None,
    }
    with_app(|app| {
        if let Err(error) = app.handle(message, wparam, lparam) {
            log::write(&format!("error: {error}"));
            app.abort();
        }
        LRESULT(0)
    })
}

/// `None` while the app is busy: showing or moving the window sends messages back here.
fn with_app<R>(body: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(body))
}
