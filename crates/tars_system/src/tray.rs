//! The icon beside the clock, its menu, notifications, and a key that works in
//! every app. They all need a window that Windows can send messages to, so there
//! is a hidden one on a thread of its own.

use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
                RegisterHotKey, UnregisterHotKey,
            },
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIM_ADD,
                NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT,
                NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW,
                DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW,
                GetCursorPos, GetMessageW, GetWindowThreadProcessId, HICON, IDI_APPLICATION,
                LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
                RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TPM_RETURNCMD,
                TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
                WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_ENDSESSION, WM_HOTKEY, WM_NULL, WNDCLASSW,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::Keys;

const CLASS: PCWSTR = w!("TarsHelper");
const ICON: u32 = 1;
const KEYS: i32 = 1;
/// The icon of the app, as `build.rs` of the app numbers it.
const APP_ICON: u16 = 1;

/// The icon was used.
const FROM_ICON: u32 = WM_APP + 1;
/// There are commands in the channel.
const HAS_COMMANDS: u32 = WM_APP + 2;
/// Tars was started again.
const SHOW: u32 = WM_APP + 3;
/// `NIN_KEYSELECT`: the icon was chosen with the keyboard.
const KEY_SELECT: u32 = NIN_SELECT | 1;

/// Windows ends an app that takes longer than five seconds.
const TIME_TO_SAVE: Duration = Duration::from_millis(4500);

const OPEN: usize = 1;
const QUICK_NOTE: usize = 2;
const QUIT: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    #[error("could not start the thread for the tray")]
    Thread(#[from] std::io::Error),
    #[error("Windows refused the window for the tray")]
    Window(#[from] windows::core::Error),
}

/// What the user did outside of the windows of Tars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    QuickNote,
    Quit,
    /// A notification with this name was clicked.
    Clicked(String),
    /// Another app already has the keys for a quick note.
    KeysTaken,
}

enum Command {
    ShowIcon(bool),
    SetKeys(Option<Keys>),
    Notify {
        name: String,
        title: String,
        text: String,
    },
    Stop,
}

/// The hidden window. Dropping it takes the icon away.
pub struct Tray {
    commands: mpsc::Sender<Command>,
    /// The handle, as a number so that it can be sent between threads.
    window: isize,
    thread: Option<thread::JoinHandle<()>>,
    /// Windows shuts down, or an installer asked Tars to close.
    is_ending: Arc<AtomicBool>,
}

impl Tray {
    /// `name` tells one copy of Tars from another. [`show_running`] finds it.
    pub fn start(
        name: &str,
        on_event: impl Fn(TrayEvent) + Send + 'static,
    ) -> Result<Self, TrayError> {
        let (commands, waiting) = mpsc::channel();
        let (opened, window) = mpsc::sync_channel(1);
        let name = HSTRING::from(name);
        let is_ending = Arc::new(AtomicBool::new(false));
        let ending = is_ending.clone();
        let thread = thread::Builder::new()
            .name("tray".into())
            .spawn(move || run(&name, waiting, Box::new(on_event), ending, &opened))?;
        // The other end is only dropped if the thread panicked.
        let window = window
            .recv()
            .map_err(|_| std::io::Error::other("the tray stopped"))??;
        Ok(Self {
            commands,
            window,
            thread: Some(thread),
            is_ending,
        })
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            tracing::warn!("the tray has stopped");
            return;
        }
        post(HWND(self.window as _), HAS_COMMANDS);
    }

    pub fn show_icon(&self, is_shown: bool) {
        self.send(Command::ShowIcon(is_shown));
    }

    /// The keys that ask for a quick note in every app.
    pub fn set_keys(&self, keys: Option<Keys>) {
        self.send(Command::SetKeys(keys));
    }

    /// Shows a notification. A click on it gives `name` back.
    pub fn notify(&self, name: String, title: String, text: String) {
        self.send(Command::Notify { name, title, text });
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if self.is_ending.load(Ordering::Acquire) {
            // The thread holds Windows back until the app has ended.
            return;
        }
        self.send(Command::Stop);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the tray stopped by a panic");
        }
    }
}

#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn post(window: HWND, message: u32) {
    // SAFETY: posting to a window that is gone only gives an error.
    if let Err(error) = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) } {
        tracing::warn!("could not reach the tray: {error}");
    }
}

/// Brings the copy of Tars with this name to the front, if one is running.
#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
pub fn show_running(name: &str) -> bool {
    // SAFETY: the texts live until the calls return, and the handle is only
    // used to send a message, which is harmless if the window is gone.
    unsafe {
        let Ok(window) = FindWindowW(CLASS, &HSTRING::from(name)) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        // Without this, Windows only lets its button blink.
        if let Err(error) = AllowSetForegroundWindow(process) {
            tracing::debug!("the other window may stay behind: {error}");
        }
        PostMessageW(Some(window), SHOW, WPARAM(0), LPARAM(0)).is_ok()
    }
}

struct State {
    commands: mpsc::Receiver<Command>,
    on_event: std::rc::Rc<dyn Fn(TrayEvent)>,
    /// Whether the user wants the icon.
    wants_icon: bool,
    /// Whether there is one now. A notification needs it too.
    has_icon: bool,
    has_keys: bool,
    /// Which notification a click is for.
    notified: Option<String>,
    /// Sent when the taskbar starts again and has forgotten the icon.
    taskbar_created: u32,
    is_ending: Arc<AtomicBool>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Runs `job` with the state, unless it is in use. That can only happen while
/// the menu is open, when Windows calls [`handle`] inside of itself, so the menu
/// is never opened from here.
fn with_state<R>(job: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| {
        let mut state = state.try_borrow_mut().ok()?;
        state.as_mut().map(job)
    })
}

fn tell(event: TrayEvent) {
    // Called without holding the state, as it is not ours.
    if let Some(on_event) = with_state(|state| state.on_event.clone()) {
        on_event(event);
    }
}

#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn run(
    name: &HSTRING,
    commands: mpsc::Receiver<Command>,
    on_event: Box<dyn Fn(TrayEvent)>,
    is_ending: Arc<AtomicBool>,
    opened: &mpsc::SyncSender<windows::core::Result<isize>>,
) {
    // SAFETY: the class and its procedure live as long as the app, and all
    // texts until the calls return.
    let window = unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            lpszClassName: CLASS,
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            ..Default::default()
        };
        // It fails if the class is already there, and then that one is used.
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            name,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(class.hInstance),
            None,
        )
    };
    let window = match window {
        Ok(window) => window,
        Err(error) => {
            // Nobody waits for the answer if the app is closing.
            opened.send(Err(error)).ok();
            return;
        }
    };
    // SAFETY: the text is a constant.
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    STATE.set(Some(State {
        commands,
        on_event: on_event.into(),
        wants_icon: false,
        has_icon: false,
        has_keys: false,
        notified: None,
        taskbar_created,
        is_ending,
    }));
    opened.send(Ok(window.0 as isize)).ok();
    let mut message = MSG::default();
    // SAFETY: `message` is a valid place for the answer. Zero means to stop, and
    // below zero is an error, which only a wrong handle can cause.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            // It only says whether the message was a key.
            _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    STATE.set(None);
}

#[expect(unsafe_code, reason = "Windows calls this")]
extern "system" fn procedure(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    if handle(window, message, wide, long) {
        return LRESULT(0);
    }
    // SAFETY: the arguments are the ones that Windows called with.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

/// Gives whether the message was for us.
fn handle(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> bool {
    match message {
        HAS_COMMANDS => {
            while let Some(Ok(command)) = with_state(|state| state.commands.try_recv()) {
                obey(window, command);
            }
        }
        SHOW => tell(TrayEvent::Open),
        FROM_ICON => from_icon(window, (long.0 as u32) & 0xFFFF),
        WM_HOTKEY if wide.0 == KEYS as usize => tell(TrayEvent::QuickNote),
        // Zero means that another app refused, so that nothing ends.
        WM_ENDSESSION if wide.0 != 0 => {
            with_state(|state| state.is_ending.store(true, Ordering::Release));
            tell(TrayEvent::Quit);
            // Once this returns, Windows may end the app at any time. Nothing is
            // ever sent here, so this waits until the app is gone.
            let (_keep, never) = mpsc::channel::<()>();
            never.recv_timeout(TIME_TO_SAVE).ok();
        }
        WM_DESTROY => {
            #[expect(unsafe_code, reason = "Windows has no safe interface for this")]
            // SAFETY: it only ends the loop of this thread.
            unsafe {
                PostQuitMessage(0);
            }
        }
        _ => {
            let is_new_taskbar = with_state(|state| state.taskbar_created == message);
            if is_new_taskbar != Some(true) {
                return false;
            }
            with_state(|state| {
                state.has_icon = false;
                update_icon(window, state);
            });
        }
    }
    true
}

fn from_icon(window: HWND, event: u32) {
    match event {
        NIN_SELECT | KEY_SELECT => tell(TrayEvent::Open),
        WM_CONTEXTMENU => match ask(window) {
            OPEN => tell(TrayEvent::Open),
            QUICK_NOTE => tell(TrayEvent::QuickNote),
            QUIT => tell(TrayEvent::Quit),
            _ => {}
        },
        NIN_BALLOONUSERCLICK | NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE => {
            let name = with_state(|state| {
                let name = state.notified.take();
                update_icon(window, state);
                name
            });
            if let Some(Some(name)) = name
                && event == NIN_BALLOONUSERCLICK
            {
                tell(TrayEvent::Clicked(name));
            }
        }
        _ => {}
    }
}

/// Opens the menu and waits for the answer. The state must not be in use.
#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn ask(window: HWND) -> usize {
    let show = || -> windows::core::Result<usize> {
        // SAFETY: the menu is ours until it is destroyed below, and all texts
        // are constants.
        unsafe {
            let menu = CreatePopupMenu()?;
            AppendMenuW(menu, MF_STRING, OPEN, w!("Open Tars"))?;
            AppendMenuW(menu, MF_STRING, QUICK_NOTE, w!("Quick Note"))?;
            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            AppendMenuW(menu, MF_STRING, QUIT, w!("Quit Tars"))?;
            let mut place = POINT::default();
            GetCursorPos(&mut place)?;
            // Without these two, the menu stays open when the user clicks
            // elsewhere. It fails if another app won't give up the front, and
            // then the menu still works.
            _ = SetForegroundWindow(window);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, place.x, place.y, None, window, None);
            PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0))?;
            DestroyMenu(menu)?;
            Ok(usize::try_from(chosen.0).unwrap_or(0))
        }
    };
    show().unwrap_or_else(|error| {
        tracing::warn!("could not show the menu of the tray: {error}");
        0
    })
}

fn obey(window: HWND, command: Command) {
    let is_taken = with_state(|state| {
        match command {
            Command::ShowIcon(is_shown) => {
                state.wants_icon = is_shown;
                update_icon(window, state);
            }
            Command::SetKeys(keys) => return !set_keys(window, state, keys),
            Command::Notify { name, title, text } => {
                state.notified = Some(name);
                update_icon(window, state);
                let mut data = icon_data(window);
                data.uFlags = NIF_INFO;
                data.dwInfoFlags = NIIF_INFO;
                write_text(&mut data.szInfoTitle, &title);
                write_text(&mut data.szInfo, &text);
                notify_icon(NIM_MODIFY, &data);
            }
            Command::Stop => {
                state.wants_icon = false;
                state.notified = None;
                update_icon(window, state);
                set_keys(window, state, None);
                #[expect(unsafe_code, reason = "Windows has no safe interface for this")]
                // SAFETY: the window belongs to this thread.
                if let Err(error) = unsafe { DestroyWindow(window) } {
                    tracing::warn!("could not close the tray: {error}");
                }
            }
        }
        false
    });
    if is_taken == Some(true) {
        tell(TrayEvent::KeysTaken);
    }
}

/// Gives whether the keys are free, or none are wanted.
#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn set_keys(window: HWND, state: &mut State, keys: Option<Keys>) -> bool {
    if std::mem::take(&mut state.has_keys) {
        // SAFETY: the window belongs to this thread.
        if let Err(error) = unsafe { UnregisterHotKey(Some(window), KEYS) } {
            tracing::warn!("could not give up the keys for a quick note: {error}");
        }
    }
    let Some(keys) = keys else {
        return true;
    };
    let pressed = [
        (keys.alt, MOD_ALT),
        (keys.control, MOD_CONTROL),
        (keys.shift, MOD_SHIFT),
        (keys.windows, MOD_WIN),
    ];
    let with = pressed
        .into_iter()
        .filter(|(is_pressed, _)| *is_pressed)
        .fold(MOD_NOREPEAT, |all: HOT_KEY_MODIFIERS, (_, one)| all | one);
    // SAFETY: the window belongs to this thread.
    let result = unsafe { RegisterHotKey(Some(window), KEYS, with, u32::from(keys.code)) };
    state.has_keys = result.is_ok();
    state.has_keys
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON,
        ..Default::default()
    }
}

/// Copies as much of a text as fits, and ends it with a zero.
fn write_text<const N: usize>(place: &mut [u16; N], text: &str) {
    let mut used = 0;
    for char in text.chars() {
        let mut units = [0; 2];
        let units = char.encode_utf16(&mut units);
        if used + units.len() >= N {
            break;
        }
        place[used..used + units.len()].copy_from_slice(units);
        used += units.len();
    }
    place[used..].fill(0);
}

#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn notify_icon(
    message: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE,
    data: &NOTIFYICONDATAW,
) -> bool {
    // SAFETY: the data is complete, says how long it is, and lives until the
    // call returns.
    let is_done = unsafe { Shell_NotifyIconW(message, data) }.as_bool();
    if !is_done {
        tracing::warn!(message = message.0, "Windows refused the icon in the tray");
    }
    is_done
}

fn update_icon(window: HWND, state: &mut State) {
    let is_needed = state.wants_icon || state.notified.is_some();
    if is_needed == state.has_icon {
        return;
    }
    let mut data = icon_data(window);
    if !is_needed {
        notify_icon(NIM_DELETE, &data);
        state.has_icon = false;
        return;
    }
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = FROM_ICON;
    data.hIcon = app_icon();
    write_text(&mut data.szTip, "Tars");
    state.has_icon = notify_icon(NIM_ADD, &data);
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    if state.has_icon {
        notify_icon(NIM_SETVERSION, &data);
    }
}

#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn app_icon() -> HICON {
    // SAFETY: a number below 65536 in place of a name is how icons are found by
    // number, and shared icons need not be freed.
    unsafe {
        let app = GetModuleHandleW(None).unwrap_or_default();
        LoadIconW(Some(app.into()), PCWSTR(APP_ICON as usize as *const u16))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_cut_between_letters() {
        let mut place = [7_u16; 5];
        write_text(&mut place, "ab🙂🙂");
        assert_eq!(String::from_utf16_lossy(&place[..4]), "ab🙂");
        assert_eq!(place[4], 0);
        write_text(&mut place, "x");
        assert_eq!(place, [u16::from(b'x'), 0, 0, 0, 0]);
    }

    #[test]
    fn a_second_copy_reaches_the_first() {
        let name = format!("tars-test-{}", std::process::id());
        assert!(!show_running(&name));
        let (send, events) = mpsc::channel();
        let tray = Tray::start(&name, move |event| send.send(event).unwrap()).unwrap();
        assert!(show_running(&name));
        assert_eq!(events.recv().unwrap(), TrayEvent::Open);
        drop(tray);
        assert!(!show_running(&name));
    }

    #[test]
    fn windows_can_close_the_app() {
        let name = format!("tars-test-end-{}", std::process::id());
        let (send, events) = mpsc::channel();
        let tray = Tray::start(&name, move |event| send.send(event).unwrap()).unwrap();
        #[expect(unsafe_code, reason = "Windows has no safe interface for this")]
        // SAFETY: the window belongs to the tray above.
        unsafe {
            let window = Some(HWND(tray.window as _));
            PostMessageW(window, WM_ENDSESSION, WPARAM(0), LPARAM(0)).unwrap();
            PostMessageW(window, WM_ENDSESSION, WPARAM(1), LPARAM(0)).unwrap();
        }
        assert_eq!(events.recv().unwrap(), TrayEvent::Quit);
        // The app can end while the tray holds Windows back.
        let started = std::time::Instant::now();
        drop(tray);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(events.try_recv().is_err());
    }
}
