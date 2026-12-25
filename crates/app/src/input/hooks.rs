//! Low-level hooks on a dedicated thread. The callbacks only update a small state and post
//! messages: Windows silently removes hooks that are slow to answer.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use radialdeck_core::config::{Modifiers, SideButton, Triggers};
use radialdeck_core::interaction::{Effect, Event, Position, Trigger};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use super::INJECTED_TAG;
use crate::{log, messages};

const WM_WHEEL_CLOSED: u32 = WM_APP + 101;
const WM_RESET: u32 = WM_APP + 102;

/// True while a pointer message is waiting in the UI queue: fast mice must not flood it.
pub static POINTER_POSTED: AtomicBool = AtomicBool::new(false);

/// Latest pointer position, packed. Hooks run before Windows moves the cursor, so on another
/// thread GetCursorPos can still return the previous position.
static POINTER: AtomicIsize = AtomicIsize::new(0);

pub fn pointer() -> Position {
    unpack(POINTER.load(Ordering::Acquire))
}

pub fn set_pointer(at: Position) {
    POINTER.store(pack(at), Ordering::Release);
}

struct State {
    settings: Triggers,
    trigger: Trigger,
    ui: HWND,
    timer: usize,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct HookThread {
    id: u32,
    handle: Option<JoinHandle<()>>,
}

impl HookThread {
    pub fn start(ui: HWND, settings: Triggers) -> Result<Self> {
        let ui = ui.0 as usize;
        let (ready, started) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("hooks".into())
            .spawn(move || run(HWND(ui as *mut _), settings, &ready))
            .expect("cannot start the hook thread");
        let id = started.recv().expect("hook thread died at startup")?;
        Ok(Self {
            id,
            handle: Some(handle),
        })
    }

    /// Tells the trigger that the UI closed the wheel by itself.
    pub fn wheel_closed(&self) {
        post_thread(self.id, WM_WHEEL_CLOSED);
    }

    /// Forgets held keys and buttons: their release happens on the lock screen, out of sight.
    pub fn reset(&self) {
        post_thread(self.id, WM_RESET);
    }
}

impl Drop for HookThread {
    fn drop(&mut self) {
        post_thread(self.id, WM_QUIT);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct Hook(HHOOK);

impl Hook {
    fn install(id: WINDOWS_HOOK_ID, callback: HOOKPROC) -> Result<Self> {
        // SAFETY: the callback is a static function living in this module.
        unsafe {
            let module = GetModuleHandleW(None)?;
            SetWindowsHookExW(id, callback, Some(module.into()), 0).map(Self)
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: the handle came from SetWindowsHookExW and is released once.
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

fn run(ui: HWND, settings: Triggers, ready: &mpsc::Sender<Result<u32>>) {
    STATE.set(Some(State {
        settings,
        trigger: Trigger::new(settings.mouse.move_px),
        ui,
        timer: 0,
    }));

    let mut msg = MSG::default();
    // SAFETY: plain calls on the current thread. PeekMessage creates the message queue, so
    // posts made right after `ready` are not lost.
    let id = unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        GetCurrentThreadId()
    };

    let hooks = Hook::install(WH_KEYBOARD_LL, Some(keyboard_proc))
        .and_then(|k| Hook::install(WH_MOUSE_LL, Some(mouse_proc)).map(|m| (k, m)));
    let _hooks = match hooks {
        Ok(hooks) => {
            let _ = ready.send(Ok(id));
            hooks
        }
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };

    // SAFETY: standard message loop with a valid MSG. The hook callbacks run inside GetMessageW.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        match msg.message {
            WM_TIMER => {
                dispatch(Event::HoldElapsed);
            }
            WM_RESET => STATE.with_borrow_mut(|state| {
                if let Some(state) = state {
                    state.trigger.reset();
                }
            }),
            WM_WHEEL_CLOSED => {
                dispatch(Event::Closed);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, Windows passes a valid KBDLLHOOKSTRUCT for the whole call.
        let info = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != INJECTED_TAG && guarded(|| on_key(wparam.0 as u32, info.vkCode)) {
            return LRESULT(1);
        }
    }
    // SAFETY: forwards the untouched arguments.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, Windows passes a valid MSLLHOOKSTRUCT for the whole call.
        let info = unsafe { *(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.dwExtraInfo != INJECTED_TAG && guarded(|| on_mouse(wparam.0 as u32, &info)) {
            return LRESULT(1);
        }
    }
    // SAFETY: forwards the untouched arguments.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// A panic must never cross into Windows or block input: log, reset, let the event through.
fn guarded(body: impl FnOnce() -> bool) -> bool {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or_else(|_| {
        log::write("error: panic in a hook callback, trigger reset");
        STATE.with(|state| {
            if let Ok(mut state) = state.try_borrow_mut()
                && let Some(state) = state.as_mut()
            {
                state.trigger.reset();
                post_ui(state.ui, messages::WHEEL_CANCEL, 0);
            }
        });
        false
    })
}

fn on_key(message: u32, vk: u32) -> bool {
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    if vk == u32::from(VK_ESCAPE.0) {
        return dispatch(Event::Esc { down });
    }
    let keyboard = settings().keyboard;
    if keyboard.enabled && vk == u32::from(keyboard.chord.key) {
        return dispatch(Event::MainKey {
            down,
            chord: down && keyboard.chord.matches(held_modifiers()),
        });
    }
    false
}

fn on_mouse(message: u32, info: &MSLLHOOKSTRUCT) -> bool {
    let at = (info.pt.x, info.pt.y);
    set_pointer(at);
    match message {
        WM_MOUSEMOVE => dispatch(Event::Move { at }),
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let mouse = settings().mouse;
            mouse.enabled
                && (info.mouseData >> 16) as u16 == button_code(mouse.button)
                && dispatch(Event::SideButton {
                    down: message == WM_XBUTTONDOWN,
                    at,
                })
        }
        WM_RBUTTONDOWN => dispatch(Event::RightButton { down: true }),
        WM_RBUTTONUP => dispatch(Event::RightButton { down: false }),
        _ => false,
    }
}

fn settings() -> Triggers {
    STATE.with_borrow(|state| state.as_ref().map(|s| s.settings).unwrap_or_default())
}

fn button_code(button: SideButton) -> u16 {
    match button {
        SideButton::XButton1 => XBUTTON1,
        SideButton::XButton2 => XBUTTON2,
    }
}

fn held_modifiers() -> Modifiers {
    Modifiers {
        ctrl: is_down(VK_CONTROL),
        left_alt: is_down(VK_LMENU),
        right_alt: is_down(VK_RMENU),
        shift: is_down(VK_SHIFT),
        win: is_down(VK_LWIN) || is_down(VK_RWIN),
    }
}

pub fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no pointers involved.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Feeds the state machine and performs its effect. Returns whether to swallow the event.
fn dispatch(event: Event) -> bool {
    STATE.with_borrow_mut(|state| {
        let Some(state) = state.as_mut() else {
            return false;
        };
        let reaction = state.trigger.handle(event);

        if state.timer != 0 && !state.trigger.is_pending() {
            // SAFETY: the id came from SetTimer on this thread.
            let _ = unsafe { KillTimer(None, state.timer) };
            state.timer = 0;
        }

        match reaction.effect {
            Effect::None => {}
            Effect::OpenAtCursor => {
                let at = cursor();
                set_pointer(at);
                post_ui(state.ui, messages::WHEEL_OPEN, pack(at));
            }
            Effect::OpenAt(at) => post_ui(state.ui, messages::WHEEL_OPEN, pack(at)),
            Effect::PointerMoved => {
                if !POINTER_POSTED.swap(true, Ordering::AcqRel) {
                    post_ui(state.ui, messages::WHEEL_POINTER, 0);
                }
            }
            Effect::CommitAtCursor => post_ui(state.ui, messages::WHEEL_COMMIT, pack(cursor())),
            Effect::CommitAt(at) => post_ui(state.ui, messages::WHEEL_COMMIT, pack(at)),
            Effect::Cancel => post_ui(state.ui, messages::WHEEL_CANCEL, 0),
            Effect::StartHoldTimer => {
                // SAFETY: thread timer without callback; it arrives as WM_TIMER in `run`.
                state.timer = unsafe { SetTimer(None, 0, state.settings.mouse.hold_ms, None) };
            }
            Effect::ReplayClick => {
                let button = button_code(state.settings.mouse.button);
                post_ui(state.ui, messages::REPLAY_CLICK, isize::from(button as i16));
            }
        }
        reaction.swallow
    })
}

pub fn cursor() -> Position {
    let mut point = POINT::default();
    // SAFETY: valid out pointer.
    let _ = unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

fn pack((x, y): Position) -> isize {
    ((i64::from(x) << 32) | i64::from(y as u32)) as isize
}

pub fn unpack(value: isize) -> Position {
    ((value >> 32) as i32, value as i32)
}

fn post_ui(ui: HWND, message: u32, lparam: isize) {
    // SAFETY: posting carries plain integers; a dead window only yields an error.
    let _ = unsafe { PostMessageW(Some(ui), message, WPARAM(0), LPARAM(lparam)) };
}

fn post_thread(id: u32, message: u32) {
    // SAFETY: posting carries plain integers; a dead thread only yields an error.
    let _ = unsafe { PostThreadMessageW(id, message, WPARAM(0), LPARAM(0)) };
}

/// Never call this from the hook thread: Windows needs that thread to run the hooks for the
/// injected events, and would hold the click back until the hook timeout (about 300 ms).
pub fn replay_click(button: u32) {
    send_mouse(&[(MOUSEEVENTF_XDOWN, button), (MOUSEEVENTF_XUP, button)]);
}

/// A tagged event that does nothing. It makes this process the last one to send input, which
/// is what Windows asks for before it accepts SetForegroundWindow.
pub fn send_empty_input() {
    send_mouse(&[(MOUSE_EVENT_FLAGS(0), 0)]);
}

fn send_mouse(events: &[(MOUSE_EVENT_FLAGS, u32)]) {
    let inputs: Vec<INPUT> = events
        .iter()
        .map(|&(flags, data)| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    mouseData: data as _,
                    dwExtraInfo: INJECTED_TAG,
                    ..Default::default()
                },
            },
        })
        .collect();
    // SAFETY: the slice holds fully initialised INPUT values and the size matches.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        log::write("error: SendInput was blocked");
    }
}
