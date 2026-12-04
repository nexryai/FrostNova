//! A private authentication conversation between the launcher and FrostNova's window.
use glib::{MainLoop, translate::from_glib_full};
use serde::{Deserialize, Serialize};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io,
    os::fd::{AsRawFd, FromRawFd},
    os::unix::net::UnixDatagram,
    process::{Command, Output, Stdio},
    sync::Arc,
    time::Duration,
};
use tauri::{AppHandle, Emitter};

const EVENT: &str = "polkit-prompt";
const PACKET_SIZE: usize = 64 * 1024;

type Publish = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *const *const c_char,
    u32,
    bool,
);

unsafe extern "C" {
    fn fn_polkit_register(
        publish: Publish,
        data: *mut c_void,
        error: *mut *mut glib::ffi::GError,
    ) -> *mut c_void;
    fn fn_polkit_expect_caller(handle: *mut c_void, pid: u32);
    fn fn_polkit_choose(handle: *mut c_void, index: u32);
    fn fn_polkit_response(handle: *mut c_void, text: *const c_char);
    fn fn_polkit_cancel(handle: *mut c_void);
    fn fn_polkit_unregister(handle: *mut c_void);
    fn g_unix_fd_add(
        fd: libc::c_int,
        condition: glib::ffi::GIOCondition,
        callback: unsafe extern "C" fn(libc::c_int, glib::ffi::GIOCondition, *mut c_void) -> i32,
        data: *mut c_void,
    ) -> u32;
}

// Preserve message boundaries, and detect when either process closes its socket.
pub fn channel() -> io::Result<(Ui, Agent)> {
    let mut sockets = [0; 2];
    if unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
            0,
            sockets.as_mut_ptr(),
        )
    } == -1
    {
        return Err(io::Error::last_os_error());
    }
    let [ui, agent] = sockets.map(|fd| unsafe { UnixDatagram::from_raw_fd(fd) });
    ui.set_write_timeout(Some(Duration::from_millis(100)))?;
    agent.set_write_timeout(Some(Duration::from_millis(100)))?;
    Ok((
        Ui(Arc::new(ui)),
        Agent {
            socket: agent,
            id: 0,
        },
    ))
}

#[derive(Clone)]
pub struct Ui(Arc<UnixDatagram>);

impl Ui {
    pub fn start(&self, app: AppHandle) {
        let socket = self.0.clone();
        std::thread::spawn(move || {
            let mut packet = vec![0; PACKET_SIZE];
            while let Ok(size) = socket.recv(&mut packet) {
                if size == 0 {
                    break;
                }
                if let Ok(prompt) = serde_json::from_slice::<Option<Prompt>>(&packet[..size]) {
                    let _ = app.emit_to("main", EVENT, prompt);
                }
            }
            let _ = app.emit_to("main", EVENT, None::<Prompt>);
        });
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prompt {
    id: u32,
    operation: String,
    accounts: Vec<String>,
    account: Option<String>,
    question: Option<String>,
    echo: bool,
    notice: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Reply {
    Choose { index: u32 },
    Answer { text: String },
    Cancel,
}

#[derive(Deserialize, Serialize)]
struct Response {
    id: u32,
    reply: Reply,
}

#[tauri::command]
pub fn polkit_reply(ui: tauri::State<'_, Ui>, id: u32, reply: Reply) -> Result<(), String> {
    if let Reply::Answer { text } = &reply
        && (text.len() > 4096 || text.contains(['\0', '\r', '\n']))
    {
        return Err("The authentication response is invalid".into());
    }
    let packet = serde_json::to_vec(&Response { id, reply }).map_err(|error| error.to_string())?;
    ui.0.send(&packet).map_err(|error| error.to_string())?;
    Ok(())
}

pub struct Agent {
    socket: UnixDatagram,
    id: u32,
}

struct Conversation<'a> {
    agent: &'a mut Agent,
    operation: &'static str,
    prompt: Option<Prompt>,
    handle: *mut c_void,
    disconnected: bool,
}

fn text(value: *const c_char) -> String {
    // Every string passed by the native listener is NUL-terminated.
    unsafe { CStr::from_ptr(value) }
        .to_string_lossy()
        .into_owned()
}

unsafe extern "C" fn publish(
    data: *mut c_void,
    event: *const c_char,
    message: *const c_char,
    accounts: *const *const c_char,
    count: u32,
    echo: bool,
) {
    let state = unsafe { &mut *data.cast::<Conversation<'_>>() };
    let event = unsafe { CStr::from_ptr(event) };
    match event.to_bytes() {
        b"begin" => {
            state.agent.id = state.agent.id.wrapping_add(1);
            let accounts = unsafe { std::slice::from_raw_parts(accounts, count as usize) };
            state.prompt = Some(Prompt {
                id: state.agent.id,
                operation: state.operation.to_owned(),
                accounts: accounts.iter().map(|account| text(*account)).collect(),
                account: (accounts.len() == 1).then(|| text(accounts[0])),
                question: None,
                echo: false,
                notice: String::new(),
            });
        }
        b"prompt" => {
            if let Some(prompt) = &mut state.prompt {
                state.agent.id = state.agent.id.wrapping_add(1);
                prompt.id = state.agent.id;
                prompt.question = Some(text(message));
                prompt.echo = echo;
            }
        }
        b"notice" => {
            if let Some(prompt) = &mut state.prompt {
                prompt.notice = text(message);
            }
        }
        b"closed" => state.prompt = None,
        _ => return,
    }
    if let Ok(packet) = serde_json::to_vec(&state.prompt) {
        let _ = state.agent.socket.send(&packet);
    }
}

unsafe extern "C" fn respond(
    _fd: libc::c_int,
    condition: glib::ffi::GIOCondition,
    data: *mut c_void,
) -> i32 {
    let state = unsafe { &mut *data.cast::<Conversation<'_>>() };
    let handle = state.handle;
    let mut packet = vec![0; PACKET_SIZE];
    if condition & glib::ffi::G_IO_IN != 0
        && let Ok(size @ 1..) = state.agent.socket.recv(&mut packet)
    {
        if let Ok(response) = serde_json::from_slice::<Response>(&packet[..size])
            && let Some(prompt) = state
                .prompt
                .as_mut()
                .filter(|prompt| prompt.id == response.id)
        {
            // Native calls can synchronously publish another event. Release the
            // borrow of the conversation before calling them.
            match response.reply {
                Reply::Choose { index } if prompt.account.is_none() => {
                    prompt.account = prompt.accounts.get(index as usize).cloned();
                    unsafe { fn_polkit_choose(handle, index) };
                }
                Reply::Choose { .. } => {}
                Reply::Answer { text } => {
                    if let Ok(answer) = CString::new(text) {
                        unsafe { fn_polkit_response(handle, answer.as_ptr()) };
                    }
                }
                Reply::Cancel => unsafe { fn_polkit_cancel(handle) },
            }
        }
        return 1;
    }
    state.disconnected = true;
    unsafe { fn_polkit_cancel(handle) };
    0
}

impl Agent {
    pub fn run(&mut self, mut command: Command, operation: &'static str) -> Result<Output, String> {
        let mut conversation = Conversation {
            agent: self,
            operation,
            prompt: None,
            handle: std::ptr::null_mut(),
            disconnected: false,
        };
        let data = (&raw mut conversation).cast::<c_void>();
        let mut error = std::ptr::null_mut();
        let handle = unsafe { fn_polkit_register(publish, data, &mut error) };
        if handle.is_null() {
            let message = if error.is_null() {
                "Unknown error".to_owned()
            } else {
                unsafe { from_glib_full::<_, glib::Error>(error) }.to_string()
            };
            return Err(format!(
                "Could not register FrostNova’s Polkit agent: {message}"
            ));
        }
        conversation.handle = handle;
        let result = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let output = result
            .and_then(|child| {
                unsafe { fn_polkit_expect_caller(handle, child.id()) };
                let event_loop = MainLoop::new(None, false);
                let on_exit = event_loop.clone();
                let worker = std::thread::spawn(move || {
                    let result = child.wait_with_output();
                    glib::idle_add_once(move || on_exit.quit());
                    result
                });
                let source = unsafe {
                    g_unix_fd_add(
                        conversation.agent.socket.as_raw_fd(),
                        glib::ffi::G_IO_IN | glib::ffi::G_IO_HUP | glib::ffi::G_IO_ERR,
                        respond,
                        data,
                    )
                };
                event_loop.run();
                if !conversation.disconnected {
                    unsafe { glib::ffi::g_source_remove(source) };
                }
                worker
                    .join()
                    .map_err(|_| io::Error::other("Could not wait for pkexec"))?
            })
            .map_err(|error| format!("Could not run pkexec: {error}"));
        unsafe { fn_polkit_unregister(handle) };
        output
    }
}
