//! Runs the plugins and talks with them, as the documents Elgato publishes
//! for those who make plugins say (docs.elgato.com/streamdeck/sdk): each is
//! a program of its own, which comes back to this PC only through a
//! WebSocket, with a word given to it alone. The windows with the settings
//! of an action are pages of the plugin, shown by a browser.

use super::draw::Pictures;
use super::engine::{Shared, State};
use super::model::{Align, Held, Look};
use super::package::{self, Code, Plugin};
use super::pc;
use super::socket::{self, Message, Request, TEXT, frame, read_message};
use hub_device::streamdeck::{self as device, Kind};
use hub_i18n::tr;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};

/// The device as the plugins know it: not its serial number.
const DEVICE: &str = "AJAZZHUBSTREAMDECKMINI0000000001";
/// The version of Elgato's program whose messages these are.
const VERSION: &str = "6.9.0.0";
const NO_WINDOW: u32 = 0x0800_0000;
/// It should have come forward by then.
const SLOW: Duration = Duration::from_secs(40);
/// Whoever connects says in this time who it is.
const FIRST_WORDS: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });
/// Stopped by itself this many times, it is left alone.
const FALLS: u32 = 3;
const MARK: Duration = Duration::from_secs(2);

type Line = Sender<Vec<u8>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The user does not want it.
    Off,
    /// The device is not driven by the app: nothing runs.
    Waiting,
    Starting,
    Running,
    /// It has nothing to run.
    OnlyPictures,
    Failed(String),
}

struct Running {
    /// The word it has to say to be let in.
    token: String,
    child: Child,
    folder: PathBuf,
    /// The page it is, for those that are one.
    page: Option<String>,
    to: Option<Line>,
    since: Instant,
}

/// The settings of an action, open in a browser.
struct Window {
    context: u64,
    plugin: String,
    folder: PathBuf,
    page: String,
    to: Option<Line>,
    since: Instant,
}

#[derive(Default)]
struct Inner {
    /// The model the plugins are told of.
    kind: &'static Kind,
    running: HashMap<String, Running>,
    windows: HashMap<String, Window>,
    /// Those that have just come forward.
    fresh: Vec<String>,
    /// How many times each stopped by itself, and when.
    falls: HashMap<String, (u32, Instant)>,
    trouble: HashMap<String, String>,
    /// Not to be started now: their files are changing.
    held: HashSet<String>,
    globals: HashMap<String, Value>,
}

pub struct Host {
    pub folder: PathBuf,
    /// Where the browser keeps what the pages save.
    browser: PathBuf,
    port: AtomicU16,
    inner: Mutex<Inner>,
    job: Option<Job>,
}

/// The programs in it end when the app does, even badly; those they open in
/// turn stay.
struct Job(HANDLE);

// SAFETY: a handle of Windows, which any thread may use.
unsafe impl Send for Job {}
// SAFETY: as above.
unsafe impl Sync for Job {}

impl Job {
    fn new() -> Option<Self> {
        // SAFETY: a new object, and a live structure with its size.
        unsafe {
            let job = Self(CreateJobObjectW(None, None).ok()?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            let size = size_of_val(&limits) as u32;
            let limits = (&raw const limits).cast();
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, limits, size).ok()?;
            Some(job)
        }
    }

    fn add(&self, child: &Child) {
        // SAFETY: both handles are open.
        let done = unsafe { AssignProcessToJobObject(self.0, HANDLE(child.as_raw_handle())) };
        if let Err(e) = done {
            tracing::warn!(error = %e, "plugin not tied to the app");
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: ours, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A word nobody can guess.
fn token() -> String {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut bytes = [0u8; 16];
    // SAFETY: a live buffer with its length.
    let done = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    assert_eq!(done, 0, "Windows gives no random numbers");
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

pub fn context(id: u64) -> String {
    format!("{id:016x}")
}

fn device_info(kind: &Kind) -> Value {
    json!({"name": kind.name, "size": {"columns": kind.columns, "rows": kind.rows},
        "type": kind.number})
}

fn info(kind: &Kind, id: &str, version: &str) -> Value {
    let mut deck = device_info(kind);
    deck["id"] = DEVICE.into();
    json!({
        "application": {"font": "Segoe UI", "language": "en", "platform": "windows",
            "platformVersion": "10.0", "version": VERSION},
        "plugin": {"uuid": id, "version": version},
        // The pictures are kept at twice the size of a key.
        "devicePixelRatio": 2,
        "colors": {"buttonMouseOverBackgroundColor": "#464646FF",
            "buttonPressedBackgroundColor": "#303030FF",
            "buttonPressedBorderColor": "#646464FF",
            "buttonPressedTextColor": "#969696FF", "highlightColor": "#0078FFFF"},
        "devices": [deck],
    })
}

impl Held<'_> {
    /// What the plugin is told of the action, with what happened to it.
    pub fn message(&self, event: &str) -> Value {
        let mut payload = json!({
            "settings": self.action.settings, "resources": {}, "controller": "Keypad",
            "isInMultiAction": !self.alone,
        });
        if self.alone {
            payload["state"] = self.state.into();
            let (column, row) = (self.slot % self.kind.columns, self.slot / self.kind.columns);
            payload["coordinates"] = json!({"column": column, "row": row});
        } else if event.starts_with("key") {
            payload["userDesiredState"] = self.action.wanted.into();
        }
        json!({"event": event, "action": self.action.action,
            "context": context(self.action.id), "device": DEVICE, "payload": payload})
    }
}

/// An action of a plugin in view.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub context: u64,
    pub plugin: String,
    pub action: String,
    pub slot: usize,
    pub alone: bool,
    pub state: usize,
    pub look: Look,
}

impl Seen {
    fn same_place(&self, other: &Seen) -> bool {
        (self.context, self.slot, self.alone) == (other.context, other.slot, other.alone)
    }

    fn title(&self, held: &Held) -> Value {
        let look = &self.look;
        let style = match (look.bold, look.italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            (false, true) => "Italic",
            (false, false) => "Regular",
        };
        let align = match look.align {
            Align::Top => "top",
            Align::Middle => "middle",
            Align::Bottom => "bottom",
        };
        let [r, g, b] = look.color;
        let mut message = held.message("titleParametersDidChange");
        message["payload"]["title"] = look.title.clone().into();
        message["payload"]["titleParameters"] = json!({
            "fontFamily": look.font, "fontSize": look.size, "fontStyle": style,
            "fontUnderline": look.underline, "showTitle": look.show_title,
            "titleAlignment": align, "titleColor": format!("#{r:02x}{g:02x}{b:02x}"),
        });
        message
    }
}

/// What a plugin put on a key.
#[derive(Default)]
pub struct Worn {
    pub plugin: String,
    /// By state.
    pub images: HashMap<usize, String>,
    pub titles: HashMap<usize, String>,
    /// The last pictures lent, the older first.
    lent: VecDeque<String>,
}

impl Host {
    pub fn new(folder: PathBuf, browser: PathBuf) -> Self {
        Self {
            folder,
            browser,
            port: AtomicU16::new(0),
            inner: Mutex::default(),
            job: Job::new(),
        }
    }

    /// Taken after the state of the keys, never before it.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the plugin is there to hear it.
    pub fn send(&self, plugin: &str, message: &Value) -> bool {
        let inner = self.lock();
        let line = inner.running.get(plugin).and_then(|r| r.to.as_ref());
        line.is_some_and(|to| to.send(frame(TEXT, message.to_string().as_bytes())).is_ok())
    }

    /// Another model took the place of the one there was.
    pub fn set_kind(&self, kind: &'static Kind) {
        let mut inner = self.lock();
        if std::mem::replace(&mut inner.kind, kind) == kind {
            return;
        }
        let news = [
            json!({"event": "deviceDidDisconnect", "device": DEVICE}),
            json!({"event": "deviceDidConnect", "device": DEVICE,
                "deviceInfo": device_info(kind)}),
        ];
        for line in inner.running.values().filter_map(|r| r.to.as_ref()) {
            news.iter().for_each(|message| say(line, message));
        }
    }

    fn send_to_windows(&self, plugin: &str, context: Option<u64>, message: &Value) {
        let bytes = frame(TEXT, message.to_string().as_bytes());
        let fits = |w: &&Window| w.plugin == plugin && context.is_none_or(|c| c == w.context);
        for window in self.lock().windows.values().filter(fits) {
            if let Some(to) = &window.to {
                let _ = to.send(bytes.clone());
            }
        }
    }

    pub fn status(&self, plugin: &Plugin, off: bool, wanted: bool) -> Status {
        let inner = self.lock();
        if plugin.code == Code::None {
            return Status::OnlyPictures;
        }
        if off {
            return Status::Off;
        }
        if let Some(running) = inner.running.get(&plugin.id) {
            return if running.to.is_some() {
                Status::Running
            } else {
                Status::Starting
            };
        }
        match inner.trouble.get(&plugin.id) {
            Some(why) => Status::Failed(why.clone()),
            None if wanted => Status::Starting,
            None => Status::Waiting,
        }
    }

    /// Another chance for one that stopped.
    pub fn retry(&self, id: &str) {
        let mut inner = self.lock();
        inner.falls.remove(id);
        inner.trouble.remove(id);
    }

    /// Stops it, and keeps it so until `let_go`.
    pub fn hold(&self, id: &str) {
        let running = {
            let mut inner = self.lock();
            inner.held.insert(id.to_owned());
            inner.running.remove(id)
        };
        if let Some(running) = running {
            end(running);
        }
    }

    pub fn let_go(&self, id: &str) {
        self.retry(id);
        self.lock().held.remove(id);
    }

    fn global_file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.global.json"))
    }

    fn global(&self, id: &str) -> Value {
        let read = || {
            let text = std::fs::read_to_string(self.global_file(id)).ok()?;
            serde_json::from_str(&text).ok().filter(Value::is_object)
        };
        let mut inner = self.lock();
        let kept = inner.globals.entry(id.to_owned());
        kept.or_insert_with(|| read().unwrap_or(json!({}))).clone()
    }

    fn set_global(&self, id: &str, settings: &Value) {
        self.lock().globals.insert(id.to_owned(), settings.clone());
        let file = self.global_file(id);
        let part = file.with_extension("tmp");
        let done = std::fs::create_dir_all(&self.folder)
            .and_then(|()| std::fs::write(&part, settings.to_string()))
            .and_then(|()| std::fs::rename(&part, &file));
        if let Err(e) = done {
            tracing::warn!(error = %e, id, "settings of the plugin not saved");
        }
    }

    /// Lets in who says a word given out here.
    fn join(&self, token: &str, line: &Line) -> Option<Who> {
        let mut inner = self.lock();
        let running = inner.running.iter_mut().find(|(_, r)| r.token == token);
        if let Some((id, running)) = running {
            if running.to.is_some() {
                return None;
            }
            running.to = Some(line.clone());
            let id = id.clone();
            inner.fresh.push(id.clone());
            return Some(Who::Plugin(id));
        }
        let window = inner.windows.get_mut(token)?;
        window.to = Some(line.clone());
        Some(Who::Window(window.plugin.clone(), window.context))
    }

    fn leave(&self, token: &str) {
        let mut inner = self.lock();
        for running in inner.running.values_mut().filter(|r| r.token == token) {
            running.to = None;
            running.since = Instant::now();
        }
        if let Some(window) = inner.windows.get_mut(token) {
            window.to = None;
        }
    }

    pub fn take_fresh(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().fresh)
    }

    /// The file a browser asks for, and what kind it is.
    fn file(&self, path: &str) -> Option<(Vec<u8>, &'static str)> {
        let (token, name) = path.strip_prefix("/ui/")?.split_once('/')?;
        let name = String::from_utf8(socket::unescape(name)).ok()?;
        let (folder, page, window) = {
            let inner = self.lock();
            let running = inner.running.values().find(|r| r.token == token);
            match running {
                Some(r) => (r.folder.clone(), r.page.clone()?, None),
                None => {
                    let w = inner.windows.get(token)?;
                    (w.folder.clone(), w.page.clone(), Some(w.context))
                }
            }
        };
        let file = package::inside(&folder, &name)?;
        // Not through a link, either.
        let real = file.canonicalize().ok()?;
        if !real.starts_with(folder.canonicalize().ok()?) {
            return None;
        }
        let bytes = std::fs::read(real).ok()?;
        let kind = kind_of(&name);
        if name != page {
            return Some((bytes, kind));
        }
        let role = if window.is_some() { "ui" } else { "plugin" };
        Some((page_with(&bytes, token, role), kind))
    }

    /// Starts what should run and stops what should not.
    fn tend(&self, plugins: &[Arc<Plugin>], off: &[String], wanted: bool) {
        let runs = |p: &Plugin| wanted && p.code != Code::None && !off.contains(&p.id);
        let (mut gone, mut start) = (Vec::new(), Vec::new());
        {
            let mut inner = self.lock();
            let ids: Vec<String> = inner.running.keys().cloned().collect();
            for id in ids {
                if !plugins.iter().any(|p| p.id == id && runs(p)) {
                    gone.extend(inner.running.remove(&id));
                    inner.trouble.remove(&id);
                    continue;
                }
                let running = inner.running.get_mut(&id).expect("just listed");
                let ended = running.child.try_wait().ok().flatten();
                let lost = running.to.is_none() && running.since.elapsed() > SLOW;
                if ended.is_none() && !lost {
                    continue;
                }
                tracing::info!(id, ?ended, "plugin stopped by itself");
                let ran = running.since.elapsed();
                gone.extend(inner.running.remove(&id));
                let falls = inner.falls.entry(id.clone()).or_insert((0, Instant::now()));
                if ran > Duration::from_secs(120) {
                    falls.0 = 0;
                }
                *falls = (falls.0 + 1, Instant::now());
                if falls.0 >= FALLS {
                    let why = tr(
                        "Si chiude da solo appena parte.",
                        "It closes by itself as soon as it starts.",
                    );
                    inner.trouble.insert(id, why.to_owned());
                }
            }
            for plugin in plugins.iter().filter(|p| runs(p)) {
                let id = &plugin.id;
                let soon = |(n, at): &(u32, Instant)| {
                    *n > 0 && at.elapsed() < Duration::from_secs(u64::from(*n) * 2)
                };
                if !inner.running.contains_key(id)
                    && !inner.trouble.contains_key(id)
                    && !inner.held.contains(id)
                    && !inner.falls.get(id).is_some_and(soon)
                {
                    start.push(plugin.clone());
                }
            }
        }
        gone.into_iter().for_each(end);
        for plugin in start {
            self.start(&plugin);
        }
    }

    fn start(&self, plugin: &Plugin) {
        let (id, token) = (&plugin.id, token());
        let page = match &plugin.code {
            Code::Page(page) => Some(page.clone()),
            _ => None,
        };
        // Known before it can come forward: the list stays taken meanwhile.
        let mut inner = self.lock();
        if inner.held.contains(id) {
            return;
        }
        match self.launch(plugin, &token, inner.kind) {
            Ok(child) => {
                tracing::info!(id, "plugin started");
                let running = Running {
                    token,
                    child,
                    folder: plugin.folder.clone(),
                    page,
                    to: None,
                    since: Instant::now(),
                };
                inner.running.insert(id.clone(), running);
            }
            Err(e) => {
                tracing::warn!(id, error = %e, "plugin not started");
                inner.trouble.insert(id.clone(), e);
            }
        }
    }

    fn launch(&self, plugin: &Plugin, token: &str, kind: &Kind) -> Result<Child, String> {
        let port = self.port.load(Ordering::Relaxed);
        let mut command = match &plugin.code {
            Code::Program(file) => Command::new(file),
            Code::Node(file, version) => {
                let mut command = Command::new(node(*version)?);
                command.arg(file);
                command
            }
            Code::Page(page) => {
                let mut command = Command::new(edge().ok_or_else(no_edge)?);
                command
                    .args(["--headless=new", "--disable-gpu", "--disable-extensions"])
                    .args(["--no-first-run", "--no-default-browser-check"])
                    .arg("--disable-background-timer-throttling")
                    .arg("--autoplay-policy=no-user-gesture-required")
                    .arg(self.data_for(&plugin.id))
                    .arg(address(port, token, page));
                command
            }
            Code::None => return Err(String::new()),
        };
        if !matches!(plugin.code, Code::Page(_)) {
            let about = info(kind, &plugin.id, &plugin.version).to_string();
            command
                .args(["-port", &port.to_string(), "-pluginUUID", token])
                .args(["-registerEvent", "registerPlugin", "-info", &about]);
        }
        let child = command
            .current_dir(&plugin.folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(job) = &self.job {
            job.add(&child);
        }
        Ok(child)
    }

    fn data_for(&self, name: &str) -> String {
        format!("--user-data-dir={}", self.browser.join(name).display())
    }

    /// Opens the settings of an action in a window of the browser.
    pub fn open_window(&self, shared: &Shared, context: u64) -> Result<(), String> {
        let (plugin, page) = {
            let mut state = shared.lock();
            let found = state.plugin_of(context);
            let (plugin, about) = found.ok_or_else(not_running)?;
            (plugin.clone(), about.property_inspector_path.clone())
        };
        let token = token();
        let window = Window {
            context,
            plugin: plugin.id.clone(),
            folder: plugin.folder.clone(),
            page: page.replace('\\', "/"),
            to: None,
            since: Instant::now(),
        };
        let url = address(self.port.load(Ordering::Relaxed), &token, &window.page);
        {
            let mut inner = self.lock();
            // A page may be loaded again for a while.
            let old = Duration::from_secs(3600);
            let keep = |w: &Window| w.to.is_some() || w.since.elapsed() < old;
            inner.windows.retain(|_, w| keep(w));
            inner.windows.insert(token, window);
        }
        let Some(edge) = edge() else {
            return pc::website(&url, true);
        };
        let child = Command::new(edge)
            .arg(format!("--app={url}"))
            .args(["--window-size=460,680", "--no-first-run"])
            .args(["--no-default-browser-check", "--disable-extensions"])
            .arg(self.data_for("settings"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(job) = &self.job {
            job.add(&child);
        }
        Ok(())
    }

    /// A plugin that only listens, for the tests: what it is told.
    #[cfg(test)]
    pub fn stand_in(&self, id: &str) -> mpsc::Receiver<Vec<u8>> {
        let (line, told) = mpsc::channel();
        let child = Command::new("cmd")
            .args(["/c", "exit"])
            .creation_flags(NO_WINDOW)
            .spawn();
        let running = Running {
            token: String::new(),
            child: child.unwrap(),
            folder: PathBuf::new(),
            page: None,
            to: Some(line),
            since: Instant::now(),
        };
        self.lock().running.insert(id.into(), running);
        told
    }

    /// Everything stops.
    fn stop(&self) {
        let running: Vec<Running> = self.lock().running.drain().map(|(_, r)| r).collect();
        running.into_iter().for_each(end);
    }
}

/// With its line closed it should end; if it does not, it is made to.
fn end(mut running: Running) {
    running.to = None;
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(600) {
        if matches!(running.child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = running.child.kill();
    let _ = running.child.wait();
}

pub fn not_running() -> String {
    tr("Il plugin non è in funzione.", "The plugin is not running.").to_owned()
}

fn no_edge() -> String {
    tr(
        "Questo plugin ha bisogno di Microsoft Edge.",
        "This plugin needs Microsoft Edge.",
    )
    .to_owned()
}

fn edge() -> Option<PathBuf> {
    let places = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"];
    let mut places = places.iter().filter_map(std::env::var_os);
    places.find_map(|p| {
        let file = Path::new(&p).join(r"Microsoft\Edge\Application\msedge.exe");
        file.is_file().then_some(file)
    })
}

/// Each `node.exe` of this PC with its major version.
fn nodes() -> Vec<(u32, PathBuf)> {
    let mut out = Vec::new();
    // Elgato's program brings its own, in folders named after the version.
    if let Some(roaming) = std::env::var_os("APPDATA") {
        let folder = Path::new(&roaming).join(r"Elgato\StreamDeck\NodeJS");
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let version = name.split('.').next().and_then(|v| v.parse().ok());
            let file = entry.path().join("node.exe");
            if let (Some(version), true) = (version, file.is_file()) {
                out.push((version, file));
            }
        }
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    places.extend(std::env::var_os("ProgramFiles").map(|p| Path::new(&p).join("nodejs")));
    let file = places.into_iter().map(|p| p.join("node.exe"));
    if let Some(file) = file.into_iter().find(|f| f.is_file()) {
        let told = Command::new(&file)
            .arg("--version")
            .stdin(Stdio::null())
            .creation_flags(NO_WINDOW)
            .output();
        let told = told.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let version = told.ok().and_then(|t| {
            let t = t.trim().trim_start_matches('v').to_owned();
            t.split('.').next()?.parse().ok()
        });
        out.extend(version.map(|v| (v, file)));
    }
    out
}

/// The one it was made for, or the nearest newer one.
fn choose_node(mut all: Vec<(u32, PathBuf)>, wanted: u32) -> Option<PathBuf> {
    all.sort_by_key(|(v, _)| (*v < wanted, v.abs_diff(wanted)));
    all.into_iter().next().map(|(_, file)| file)
}

fn node(wanted: u32) -> Result<PathBuf, String> {
    choose_node(nodes(), wanted).ok_or_else(|| {
        tr(
            "Questo plugin ha bisogno di Node.js, che su questo PC non c'è: si scarica da nodejs.org.",
            "This plugin needs Node.js, which this PC does not have: get it from nodejs.org.",
        )
        .to_owned()
    })
}

fn address(port: u16, token: &str, page: &str) -> String {
    let mut out = format!("http://127.0.0.1:{port}/ui/{token}/");
    for b in page.bytes() {
        if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn kind_of(name: &str) -> &'static str {
    let end = name.rsplit('.').next().unwrap_or_default();
    match end.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The page with what calls its function when it is ready; what to tell it
/// is asked then, so that nothing old is told. Behind it the dark colour
/// those pages are made for.
fn page_with(bytes: &[u8], token: &str, role: &str) -> Vec<u8> {
    let mut out = b"<!DOCTYPE html><style>html{background:#2d2d2d}</style>".to_vec();
    out.extend(bytes);
    out.extend(
        format!(
            "\n<script>document.title||(document.title='Stream Deck');\
             addEventListener('load',async()=>{{\
             const a=await(await fetch('/start/{role}/{token}')).json();\
             (window.connectElgatoStreamDeckSocket||window.connectSocket)(...a)}})</script>"
        )
        .as_bytes(),
    );
    out
}

/// Who is at the other end of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Who {
    Plugin(String),
    /// The settings of an action of the plugin.
    Window(String, u64),
}

/// What a page is started with, as text in a list.
fn start_words(shared: &Shared, path: &str) -> Option<Value> {
    let host = &shared.host;
    let (role, token) = path.strip_prefix("/start/")?.split_once('/')?;
    let port = host.port.load(Ordering::Relaxed).to_string();
    let mut state = shared.lock();
    let of = |state: &State, id: &str| {
        let plugin = state.plugins.iter().find(|p| p.id == id)?;
        Some(info(state.config.kind, id, &plugin.version).to_string())
    };
    if role == "plugin" {
        let inner = host.lock();
        let (id, _) = inner.running.iter().find(|(_, r)| r.token == token)?;
        return Some(json!([port, token, "registerPlugin", of(&state, id)?]));
    }
    let (id, context) = {
        let inner = host.lock();
        let window = inner.windows.get(token)?;
        (window.plugin.clone(), window.context)
    };
    let about = state.config.held(context)?.message("");
    let mut action = json!({});
    for name in ["action", "context", "device", "payload"] {
        action[name] = about[name].clone();
    }
    let info = of(&state, &id)?;
    let event = "registerPropertyInspector";
    Some(json!([port, token, event, info, action.to_string()]))
}

/// Opens the door, for this PC only.
pub fn listen(shared: Arc<Shared>) -> std::io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    shared.host.port.store(port, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("streamdeck-door".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if shared.stopping() {
                    break;
                }
                let shared = shared.clone();
                std::thread::spawn(move || {
                    pc::start_thread();
                    if let Err(e) = meet(&shared, stream) {
                        tracing::debug!(error = %e, "line of a plugin closed");
                    }
                });
            }
        })?;
    Ok(())
}

/// A page of the web must not get in through the user's browser.
fn from_here(request: &Request, port: u16) -> bool {
    let ours = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host = request
        .header("Host")
        .is_some_and(|h| ours.contains(&h.to_owned()));
    host && match request.header("Origin") {
        None | Some("null" | "file://") => true,
        Some(origin) => {
            (origin.strip_prefix("http://")).is_some_and(|o| ours.contains(&o.to_owned()))
        }
    }
}

fn meet(shared: &Arc<Shared>, mut stream: TcpStream) -> std::io::Result<()> {
    let wait = Some(FIRST_WORDS);
    stream.set_read_timeout(wait)?;
    stream.set_write_timeout(wait)?;
    stream.set_nodelay(true)?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(request) = socket::read_request(&mut reader) else {
        return Ok(());
    };
    let answer = |status: &str, kind: &str, bytes: &[u8]| {
        let mut out = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n",
            bytes.len()
        )
        .into_bytes();
        out.extend(bytes);
        out
    };
    if !from_here(&request, shared.host.port.load(Ordering::Relaxed)) {
        return stream.write_all(&answer("403 Forbidden", "text/plain", b""));
    }
    let Some(open) = request.accept() else {
        let words = || start_words(shared, &request.path);
        let found = match request.method.as_str() {
            "GET" => (shared.host.file(&request.path))
                .or_else(|| Some((words()?.to_string().into_bytes(), "application/json"))),
            _ => None,
        };
        return stream.write_all(&match found {
            Some((bytes, kind)) => answer("200 OK", kind, &bytes),
            None => answer("404 Not Found", "text/plain", b""),
        });
    };
    stream.write_all(open.as_bytes())?;
    let mut held = Vec::new();
    let Message::Text(first) = read_message(&mut reader, &mut held)? else {
        return Ok(());
    };
    let first: Value = serde_json::from_str(&first)?;
    let token = first["uuid"].as_str().unwrap_or_default().to_owned();
    let (line, lines) = mpsc::channel::<Vec<u8>>();
    let Some(who) = shared.host.join(&token, &line) else {
        return stream.shutdown(Shutdown::Both);
    };
    // A plugin may be silent for hours. Said to the end that is read from:
    // on Windows each copy of a line has a wait of its own.
    reader.get_ref().set_read_timeout(None)?;
    // Written by a thread of its own: nobody waits for a slow plugin.
    let writer = std::thread::spawn(move || {
        for bytes in lines {
            if stream.write_all(&bytes).is_err() {
                break;
            }
        }
        let _ = stream.shutdown(Shutdown::Both);
    });
    greet(shared, &who, &line);
    let done = loop {
        match read_message(&mut reader, &mut held) {
            Ok(Message::Text(text)) => {
                if let Ok(message) = serde_json::from_str(&text) {
                    hear(shared, &who, &message, &line);
                }
            }
            Ok(Message::Ping(bytes)) => {
                let _ = line.send(frame(socket::PONG, &bytes));
            }
            Ok(Message::Close) => {
                let _ = line.send(frame(socket::CLOSE, &[]));
                break Ok(());
            }
            Err(e) => break Err(e),
        }
    };
    shared.host.leave(&token);
    farewell(shared, &who);
    drop(line);
    let _ = writer.join();
    done
}

fn say(line: &Line, message: &Value) {
    let _ = line.send(frame(TEXT, message.to_string().as_bytes()));
}

fn greet(shared: &Shared, who: &Who, line: &Line) {
    match who {
        Who::Plugin(_) => {
            let deck = device_info(shared.host.lock().kind);
            let news = json!({"event": "deviceDidConnect", "device": DEVICE, "deviceInfo": deck});
            say(line, &news);
        }
        Who::Window(plugin, context) => window_news(shared, plugin, *context, true),
    }
}

fn farewell(shared: &Shared, who: &Who) {
    match who {
        Who::Plugin(id) => {
            // Its pictures go away with it.
            shared.lock().worn.retain(|_, w| {
                let stays = w.plugin != *id;
                if !stays {
                    w.lent.iter().for_each(|n| shared.pictures.forget(n));
                }
                stays
            });
            shared.repaint();
        }
        Who::Window(plugin, context) => window_news(shared, plugin, *context, false),
    }
}

/// The plugin is told that the settings of an action are open, or closed.
fn window_news(shared: &Shared, plugin: &str, id: u64, open: bool) {
    let action = shared
        .lock()
        .config
        .held(id)
        .map(|h| h.action.action.clone());
    let event = if open {
        "propertyInspectorDidAppear"
    } else {
        "propertyInspectorDidDisappear"
    };
    let message = json!({"event": event, "action": action, "context": context(id),
        "device": DEVICE});
    shared.host.send(plugin, &message);
}

/// Something said by a plugin or by the settings of one of its actions.
fn hear(shared: &Shared, who: &Who, message: &Value, line: &Line) {
    let host = &shared.host;
    let (id, window) = match who {
        Who::Plugin(id) => (id.as_str(), None),
        Who::Window(id, context) => (id.as_str(), Some(*context)),
    };
    let event = message["event"].as_str().unwrap_or_default();
    let payload = &message["payload"];
    let said = message["context"].as_str();
    let said = said.and_then(|c| u64::from_str_radix(c, 16).ok());
    // The settings only act on their action, a plugin on its own ones.
    let about = window.or(said).filter(|c| {
        let mut state = shared.lock();
        state.config.held(*c).is_some_and(|h| h.action.plugin == id)
    });
    match (event, about) {
        ("setSettings", Some(c)) if payload.is_object() => {
            let news = {
                let mut state = shared.lock();
                let Some(held) = state.config.held(c) else {
                    return;
                };
                let new = held.action.settings != *payload;
                held.action.settings.clone_from(payload);
                let news = held.message("didReceiveSettings");
                if new {
                    state.changed();
                }
                news
            };
            if window.is_some() {
                host.send(id, &news);
            } else {
                host.send_to_windows(id, Some(c), &news);
            }
        }
        ("getSettings" | "getResources", Some(c)) => {
            let event = if event == "getSettings" {
                "didReceiveSettings"
            } else {
                "didReceiveResources"
            };
            let news = shared.lock().config.held(c).map(|h| h.message(event));
            if let Some(mut news) = news {
                if message["id"].is_string() {
                    news["id"] = message["id"].clone();
                }
                say(line, &news);
            }
        }
        ("setGlobalSettings", _) if payload.is_object() => {
            host.set_global(id, payload);
            let news = json!({"event": "didReceiveGlobalSettings",
                "payload": {"settings": payload}});
            if window.is_some() {
                host.send(id, &news);
            } else {
                host.send_to_windows(id, None, &news);
            }
        }
        ("getGlobalSettings", _) => {
            let mut news = json!({"event": "didReceiveGlobalSettings",
                "payload": {"settings": host.global(id)}});
            if message["id"].is_string() {
                news["id"] = message["id"].clone();
            }
            say(line, &news);
        }
        ("sendToPlugin", Some(c)) if window.is_some() => {
            let action = shared
                .lock()
                .config
                .held(c)
                .map(|h| h.action.action.clone());
            let news = json!({"event": "sendToPlugin", "action": action,
                "context": context(c), "payload": payload});
            host.send(id, &news);
        }
        ("sendToPropertyInspector", Some(c)) if window.is_none() => {
            let action = shared
                .lock()
                .config
                .held(c)
                .map(|h| h.action.action.clone());
            let news = json!({"event": "sendToPropertyInspector", "action": action,
                "context": context(c), "payload": payload});
            host.send_to_windows(id, Some(c), &news);
        }
        ("setImage", Some(c)) => wear_image(shared, id, c, payload),
        ("setTitle", Some(c)) => {
            let title = payload["title"].as_str().map(str::to_owned);
            wear(shared, id, c, &payload["state"], title, |w| &mut w.titles);
        }
        ("setState", Some(c)) => {
            let to = payload["state"].as_u64().unwrap_or(0) as usize;
            let mut state = shared.lock();
            let key = state.config.held(c).filter(|h| h.alone && h.state != to);
            if let Some(key) = key.map(|h| h.key)
                && let Some(key) = state.config.find_key(key)
            {
                key.state = to.min(key.looks.len() - 1);
                state.changed();
            }
        }
        ("showAlert" | "showOk", Some(c)) => {
            let mut state = shared.lock();
            if let Some(key) = state.config.held(c).map(|h| h.key) {
                state.mark(key, event == "showOk", MARK);
            }
        }
        ("openUrl", _) => {
            let url = payload["url"].as_str().unwrap_or_default();
            if url.starts_with("https://") || url.starts_with("http://") {
                if let Err(e) = pc::website(url, true) {
                    tracing::warn!(id, error = %e, "address not opened");
                }
            } else {
                tracing::warn!(id, "the plugin asks to open something that is not a page");
            }
        }
        // It may hold anything: it stays out of the usual log.
        ("logMessage", _) => {
            let words = payload["message"].as_str().unwrap_or_default();
            tracing::debug!(id, words, "plugin");
        }
        _ => tracing::debug!(id, event, "message of a plugin passed over"),
    }
    shared.repaint();
}

fn picture_bytes(image: &str, folder: &Path) -> Option<Vec<u8>> {
    if let Some(rest) = image.strip_prefix("data:") {
        let (kind, data) = rest.split_once(',')?;
        return if kind.ends_with("base64") {
            // Some leave the marks of an address in it.
            socket::unbase64(&String::from_utf8_lossy(&socket::unescape(data)))
        } else {
            Some(socket::unescape(data))
        };
    }
    if image.trim_start().starts_with('<') {
        return Some(image.as_bytes().to_vec());
    }
    std::fs::read(package::picture(folder, image)?).ok()
}

fn wear_image(shared: &Shared, id: &str, context: u64, payload: &Value) {
    // For the window only, not for the device.
    if payload["target"].as_u64() == Some(2) {
        return;
    }
    let image = payload["image"].as_str().filter(|i| !i.is_empty());
    let name = match image {
        None => None,
        Some(image) => {
            let folder = {
                let state = shared.lock();
                let plugin = state.plugins.iter().find(|p| p.id == id);
                plugin.map(|p| p.folder.clone()).unwrap_or_default()
            };
            let Some(bytes) = picture_bytes(image, &folder) else {
                tracing::debug!(id, "picture of a plugin not understood");
                return;
            };
            let name = format!("plugin:{context:x}:{:016x}", super::draw::sum(&bytes));
            let known = {
                let state = shared.lock();
                let worn = state.worn.get(&context);
                worn.is_some_and(|w| w.lent.contains(&name))
            };
            if !known && !shared.pictures.lend(&name, &bytes) {
                tracing::debug!(id, "picture of a plugin not readable");
                return;
            }
            Some(name)
        }
    };
    let state = &payload["state"];
    wear(shared, id, context, state, name.clone(), |w| &mut w.images);
    if let Some(name) = name
        && let Some(worn) = shared.lock().worn.get_mut(&context)
    {
        keep_last(worn, name, &shared.pictures);
    }
}

/// The pictures no key shows any more are forgotten; the last few stay, for
/// who is painting them now and for those that come again.
fn keep_last(worn: &mut Worn, name: String, pictures: &Pictures) {
    worn.lent.retain(|n| *n != name);
    worn.lent.push_back(name);
    while worn.lent.len() > 8 + worn.images.len() {
        let shown = |n: &String| worn.images.values().any(|i| i == n);
        let Some(at) = worn.lent.iter().position(|n| !shown(n)) else {
            break;
        };
        if let Some(old) = worn.lent.remove(at) {
            pictures.forget(&old);
        }
    }
}

/// `value` on one state of the key, or on all; none: what it was before.
fn wear(
    shared: &Shared,
    plugin: &str,
    context: u64,
    state: &Value,
    value: Option<String>,
    part: fn(&mut Worn) -> &mut HashMap<usize, String>,
) {
    let mut all = shared.lock();
    let states = all
        .config
        .held(context)
        .map_or(1, |h| h.action.states.max(1));
    let worn = all.worn.entry(context).or_default();
    plugin.clone_into(&mut worn.plugin);
    let one = state.as_u64().map(|s| s as usize);
    for i in (0..states).filter(|i| one.is_none_or(|o| o == *i)) {
        match &value {
            Some(value) => part(worn).insert(i, value.clone()),
            None => part(worn).remove(&i),
        };
    }
}

/// Tells the plugins what came in view, what went, and what is written.
pub fn show(shared: &Shared, before: &mut Vec<Seen>) {
    let fresh = shared.host.take_fresh();
    let mut state = shared.lock();
    let now = state.seen();
    if fresh.is_empty() && now == *before {
        return;
    }
    before.retain(|s| !fresh.contains(&s.plugin));
    for old in before.iter() {
        if now.iter().any(|n| n.same_place(old)) {
            continue;
        }
        let message = match state.config.held(old.context) {
            Some(held) => held.message("willDisappear"),
            None => {
                if let Some(worn) = state.worn.remove(&old.context) {
                    worn.lent.iter().for_each(|n| shared.pictures.forget(n));
                }
                json!({"event": "willDisappear", "action": old.action,
                    "context": context(old.context), "device": DEVICE,
                    "payload": {"settings": {}, "controller": "Keypad",
                        "isInMultiAction": !old.alone}})
            }
        };
        shared.host.send(&old.plugin, &message);
    }
    for new in &now {
        let old = before.iter().find(|o| o.same_place(new));
        let Some(held) = state.config.held(new.context) else {
            continue;
        };
        if old.is_none() {
            shared.host.send(&new.plugin, &held.message("willAppear"));
        }
        let titled = old.is_some_and(|o| (o.state, &o.look) == (new.state, &new.look));
        if new.alone && !titled {
            shared.host.send(&new.plugin, &new.title(&held));
        }
    }
    *before = now;
}

/// Reads again which plugins there are.
pub fn load(shared: &Shared) {
    let (good, bad) = package::read_all(&shared.host.folder);
    let load = shared.lock().plugin_load + 1;
    for plugin in &good {
        for action in &plugin.actions {
            for (i, state) in action.states.iter().enumerate() {
                let file = package::picture(&plugin.folder, &state.image);
                if let Some(bytes) = file.and_then(|f| std::fs::read(f).ok()) {
                    shared
                        .pictures
                        .lend(&usual_picture(load, &action.uuid, i), &bytes);
                }
            }
        }
    }
    shared.lock().set_plugins(load, good, bad);
    shared.repaint();
}

/// The name of the picture a plugin gives to a state of an action.
pub fn usual_picture(load: u32, action: &str, state: usize) -> String {
    format!("plugin:{load}:{}:{state}", action.to_lowercase())
}

/// The thread that keeps the plugins running.
pub fn tend(shared: &Shared) {
    pc::start_thread();
    load(shared);
    // What each plugin knows of the programs it watches, by its word.
    let mut known: HashMap<String, HashSet<String>> = HashMap::new();
    let (mut looked, mut last) = (None::<Instant>, Instant::now());
    while !shared.stopping() {
        let (plugins, off, wanted) = {
            let state = shared.lock();
            let off = state.config.plugins_off.clone();
            (state.plugins.clone(), off, state.runs_plugins())
        };
        shared.host.tend(&plugins, &off, wanted);
        // The thread stood still that long: so did the PC.
        if last.elapsed() > Duration::from_secs(20) {
            for plugin in &plugins {
                let news = json!({"event": "systemDidWakeUp"});
                shared.host.send(&plugin.id, &news);
            }
        }
        last = Instant::now();
        if looked.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            looked = Some(Instant::now());
            watch_programs(shared, &plugins, &mut known);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    shared.host.stop();
}

fn watch_programs(
    shared: &Shared,
    plugins: &[Arc<Plugin>],
    known: &mut HashMap<String, HashSet<String>>,
) {
    let there: Vec<(String, &Arc<Plugin>)> = {
        let inner = shared.host.lock();
        let of = |p: &Arc<Plugin>| {
            let running = inner.running.get(&p.id).filter(|r| r.to.is_some());
            running.map(|r| r.token.clone())
        };
        let watching = plugins.iter().filter(|p| !p.watches.is_empty());
        watching.filter_map(|p| Some((of(p)?, p))).collect()
    };
    known.retain(|token, _| there.iter().any(|(t, _)| t == token));
    for (token, plugin) in there {
        let names: Vec<&str> = plugin.watches.iter().map(String::as_str).collect();
        let now: HashSet<String> = device::running(&names).into_iter().collect();
        let old = known.entry(token).or_default();
        let news = [
            ("applicationDidLaunch", now.difference(old)),
            ("applicationDidTerminate", old.difference(&now)),
        ];
        for (event, names) in news {
            for name in names {
                let message = json!({"event": event, "payload": {"application": name}});
                shared.host.send(&plugin.id, &message);
            }
        }
        *old = now;
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{Action, Config, Key};
    use super::super::package::tests::{Here, manifest, plugin};
    use super::*;
    use std::io::Read;

    #[test]
    fn the_nearest_node_is_chosen() {
        let all = |v: &[u32]| {
            v.iter()
                .map(|v| (*v, PathBuf::from(v.to_string())))
                .collect()
        };
        let chosen = |v: &[u32], w| choose_node(all(v), w).map(|p| p.display().to_string());
        assert_eq!(chosen(&[18, 20, 24], 20).as_deref(), Some("20"));
        assert_eq!(chosen(&[18, 24, 26], 20).as_deref(), Some("24"));
        assert_eq!(chosen(&[16, 18], 20).as_deref(), Some("18"));
        assert_eq!(chosen(&[], 20), None);
    }

    /// Plays the part of a plugin, or of its settings.
    struct End {
        reader: BufReader<TcpStream>,
    }

    impl End {
        fn ask(port: u16, text: &str) -> TcpStream {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let text = text.replace("PORT", &port.to_string());
            stream.write_all(text.as_bytes()).unwrap();
            stream
        }

        fn new(port: u16, token: &str) -> Self {
            let stream = Self::ask(
                port,
                "GET / HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUpgrade: websocket\r\n\
                 Sec-WebSocket-Key: AAAA\r\n\r\n",
            );
            let mut end = Self {
                reader: BufReader::new(stream),
            };
            let mut byte = [0];
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                end.reader.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            assert!(head.starts_with(b"HTTP/1.1 101"));
            end.say(&json!({"event": "register", "uuid": token}));
            end
        }

        fn say(&mut self, message: &Value) {
            let bytes = frame(TEXT, message.to_string().as_bytes());
            self.reader.get_mut().write_all(&bytes).unwrap();
        }

        /// The next message about `event`.
        fn hear(&mut self, event: &str) -> Value {
            loop {
                let next = read_message(&mut self.reader, &mut Vec::new());
                let Message::Text(text) = next.expect(event) else {
                    panic!("closed before {event}");
                };
                let message: Value = serde_json::from_str(&text).unwrap();
                if message["event"] == event {
                    return message;
                }
            }
        }
    }

    fn get(port: u16, path: &str, host: &str) -> String {
        let text = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        let mut out = Vec::new();
        End::ask(port, &text).read_to_end(&mut out).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn plugins_are_told_of_another_model() {
        let here = Here::new("kinds");
        let host = Host::new(here.0.clone(), here.0.clone());
        let told = host.stand_in("org.lamp");
        host.set_kind(<&Kind>::default());
        assert!(told.try_recv().is_err());
        host.set_kind(Kind::with_id("xl").unwrap());
        let next = || {
            let bytes = told.try_recv().expect("a message");
            let Message::Text(text) = read_message(&mut &bytes[..], &mut Vec::new()).unwrap()
            else {
                panic!("not text");
            };
            serde_json::from_str::<Value>(&text).unwrap()
        };
        assert_eq!(next()["event"], "deviceDidDisconnect");
        let deck = next()["deviceInfo"].clone();
        assert_eq!(deck["size"], json!({"columns": 8, "rows": 4}));
        assert_eq!(deck["type"], 2);
    }

    const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    #[test]
    fn a_plugin_and_its_settings_are_talked_with() {
        let here = Here::new("host");
        let folder = here.0.join("plugins").join("org.lamp.sdPlugin");
        plugin(&folder, &manifest());
        let shared = Arc::new(Shared::new(
            Config::default(),
            here.0.join("images"),
            Host::new(here.0.join("plugins"), here.0.join("browser")),
        ));
        listen(shared.clone()).unwrap();
        let port = shared.host.port.load(Ordering::Relaxed);
        load(&shared);

        // A key with its action.
        let (id, key) = {
            let mut state = shared.lock();
            let lamp = state.plugins[0].clone();
            let action = lamp.make(lamp.action("org.lamp.on").unwrap());
            let Action::Plugin(made) = &action else {
                panic!("an action of a plugin");
            };
            let id = made.id;
            let place = state.place.clone();
            let key = Key::new(action, &Look::default());
            let key_id = key.id;
            state.config.put(&place, 4, key);
            (id, key_id)
        };
        // In the place of its program, one that does nothing.
        let child = Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .creation_flags(NO_WINDOW)
            .spawn()
            .unwrap();
        let running = Running {
            token: "secret".into(),
            child,
            folder: folder.clone(),
            page: None,
            to: None,
            since: Instant::now(),
        };
        let kept = &shared.host;
        kept.lock().running.insert("org.lamp".into(), running);

        let mut lamp = End::new(port, "secret");
        assert_eq!(lamp.hear("deviceDidConnect")["deviceInfo"]["type"], 1);
        let mut seen = Vec::new();
        show(&shared, &mut seen);
        let there = lamp.hear("willAppear");
        assert_eq!(there["context"], context(id));
        assert_eq!(
            there["payload"]["coordinates"],
            json!({"column": 1, "row": 1})
        );
        lamp.hear("titleParametersDidChange");

        // What it asks for is done on its own keys only.
        let settle = |ready: &dyn Fn(&mut State) -> bool| {
            let since = Instant::now();
            while !ready(&mut shared.lock()) {
                assert!(since.elapsed() < Duration::from_secs(5), "too slow");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let before = shared.lock().face(4);
        lamp.say(&json!({"event": "setImage", "context": context(id),
            "payload": {"image": PNG}}));
        lamp.say(&json!({"event": "setTitle", "context": context(id),
            "payload": {"title": "Ciao"}}));
        lamp.say(&json!({"event": "setState", "context": context(id),
            "payload": {"state": 1}}));
        settle(&|s| s.config.find_key(key).unwrap().state == 1);
        let after = shared.lock().face(4);
        assert_ne!(after.lent, before.lent);
        assert_eq!(after.look.unwrap().title, "Ciao");
        lamp.say(&json!({"event": "setSettings", "context": context(id + 1),
            "payload": {"a": 0}}));
        lamp.say(&json!({"event": "setSettings", "context": context(id),
            "payload": {"a": 1}}));
        lamp.say(&json!({"event": "getSettings", "context": context(id), "id": "x"}));
        let told = lamp.hear("didReceiveSettings");
        assert_eq!(
            (&told["payload"]["settings"]["a"], &told["id"]),
            (&json!(1), &json!("x"))
        );

        // The page of its settings.
        let window = Window {
            context: id,
            plugin: "org.lamp".into(),
            folder,
            page: "ui/a.html".into(),
            to: None,
            since: Instant::now(),
        };
        kept.lock().windows.insert("other".into(), window);
        let ours = format!("127.0.0.1:{port}");
        let page = get(port, "/ui/other/ui/a.html", &ours);
        assert!(page.contains("<p>hi</p>") && page.contains("/start/ui/other"));
        let words = get(port, "/start/ui/other", &ours);
        assert!(words.contains("registerPropertyInspector"));
        for path in [
            "/ui/other/../../secret",
            "/ui/other/%2e%2e/x",
            "/ui/none/ui/a.html",
            "/start/ui/none",
            "/",
        ] {
            assert!(get(port, path, &ours).starts_with("HTTP/1.1 404"), "{path}");
        }
        let foreign = get(port, "/ui/other/ui/a.html", "evil.example");
        assert!(foreign.starts_with("HTTP/1.1 403"));

        let mut page = End::new(port, "other");
        lamp.hear("propertyInspectorDidAppear");
        page.say(&json!({"event": "sendToPlugin", "payload": {"b": 2}}));
        assert_eq!(lamp.hear("sendToPlugin")["payload"]["b"], 2);
        page.say(&json!({"event": "setSettings", "payload": {"a": 3}}));
        assert_eq!(
            lamp.hear("didReceiveSettings")["payload"]["settings"]["a"],
            3
        );
        lamp.say(
            &json!({"event": "sendToPropertyInspector", "context": context(id),
            "payload": {"c": 4}}),
        );
        assert_eq!(page.hear("sendToPropertyInspector")["payload"]["c"], 4);
        page.say(&json!({"event": "setGlobalSettings", "payload": {"g": 5}}));
        let global = lamp.hear("didReceiveGlobalSettings");
        assert_eq!(global["payload"]["settings"]["g"], 5);
        drop(page);
        lamp.hear("propertyInspectorDidDisappear");

        // Silent for a while, it is still there.
        std::thread::sleep(FIRST_WORDS + Duration::from_millis(400));
        lamp.say(&json!({"event": "getSettings", "context": context(id)}));
        lamp.hear("didReceiveSettings");

        // The key goes away; then the plugin.
        let place = shared.lock().place.clone();
        shared.lock().config.take(&place, 4);
        show(&shared, &mut seen);
        assert_eq!(lamp.hear("willDisappear")["context"], context(id));
        kept.hold("org.lamp");
        assert!(!kept.send("org.lamp", &json!({})));
        assert!(
            End::new(port, "secret")
                .reader
                .read(&mut [0; 9])
                .unwrap_or(0)
                == 0
        );
    }
}
