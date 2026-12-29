//! The thread that keeps the line to the mouse: it asks for the presses and
//! the turns that are to do something else, and has them done.

use super::act::{self, Job, NOTCH};
use super::model::{Action, Button, Config, Gestures, Setup, Speed};
use crate::battery::{self, Alerts};
use crate::devices::Notices;
use crate::devices::elgato::stream_deck::pc;
use device::hidpp::{self, Host, Mouse, Paired, Wanted, Way};
use device::{Model, PhysicalDevice};
use eframe::egui;
use protocol::hidpp::{DpiValues, Event};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const WANTED: Wanted = Wanted {
    cable: &[0xC08A],
    receiver: &[0x407B],
    bluetooth: &[0xB020],
};

/// How long one wait for the mouse lasts.
const WAIT: Duration = Duration::from_millis(50);
/// How often a mouse that is not there is looked for behind its receiver.
const SEARCH: Duration = Duration::from_secs(4);
/// How often the program in front is looked at, and Logitech's one.
const FRONT: Duration = Duration::from_millis(300);
const PROGRAMS: Duration = Duration::from_secs(2);
const BATTERY: Duration = Duration::from_secs(60);
/// Before something the mouse did not take is sent again.
const AGAIN: Duration = Duration::from_secs(2);
/// A held button does its action again after the first, then every second.
const REPEAT: [Duration; 2] = [Duration::from_millis(400), Duration::from_millis(90)];
/// One step of the pointer's speed.
const STEP: u16 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Absent,
    /// Off, asleep or with another computer.
    Asleep,
    /// Logitech's own program is running: the buttons are its own.
    Theirs,
    /// The user wants it left alone.
    Off,
    Ours,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub link: Link,
    pub way: Option<Way>,
    pub battery: Option<u8>,
    pub charging: bool,
    pub firmware: Option<String>,
    pub values: Option<DpiValues>,
    pub dpi: Option<u16>,
    pub hosts: Vec<Host>,
    pub here: u8,
    /// Other devices behind the same receiver, for the user to ask for.
    pub others: Vec<Paired>,
}

#[derive(Default)]
pub struct State {
    pub config: Config,
    pub status: Status,
    /// Where on the screen the quick actions are wanted.
    pub panel: Option<[i32; 2]>,
    /// The computer to go to.
    pub go_to: Option<u8>,
    pub trouble: Option<String>,
}

pub struct Shared {
    state: Mutex<State>,
    ctx: egui::Context,
    stop: AtomicBool,
    /// Something was plugged in or out.
    moved: AtomicBool,
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.ctx.request_repaint();
    }
}

pub struct Worker {
    pub shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    pub jobs: Sender<Job>,
}

impl Worker {
    pub fn start(ctx: egui::Context, config: Config, notices: Notices) -> Self {
        let mut new = Self::idle(ctx, config);
        let shared = new.shared.clone();
        let failed = shared.clone();
        new.jobs = act::start(move |e| failed.tell(|s| s.trouble = Some(e)));
        let keeper = Keeper::new(shared, new.jobs.clone(), notices);
        new.thread = Some(std::thread::spawn(move || keeper.run()));
        new
    }

    /// One that touches nothing.
    pub fn idle(ctx: egui::Context, config: Config) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                config,
                ..State::default()
            }),
            ctx,
            stop: AtomicBool::new(false),
            moved: AtomicBool::new(true),
        });
        Self {
            shared,
            thread: None,
            jobs: std::sync::mpsc::channel().0,
        }
    }
}

impl Drop for Worker {
    /// The buttons go back to their own work before the app is gone.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let ours = self.shared.lock().status.link == Link::Ours;
        if let Some(thread) = self.thread.take().filter(|_| ours) {
            let until = Instant::now() + Duration::from_secs(3);
            while !thread.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// What the mouse was last told; `None`: not known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Told {
    buttons: [Option<(bool, bool)>; 4],
    wheel: Option<bool>,
    dpi: Option<u16>,
}

/// A gesture being made.
struct Moving {
    control: u16,
    gestures: Gestures,
    x: i32,
    y: i32,
    done: bool,
}

impl Moving {
    /// The action this movement completes, if it does.
    fn moved(&mut self, dx: i16, dy: i16, far: i32) -> Option<Action> {
        self.x += i32::from(dx);
        self.y += i32::from(dy);
        if self.x.abs().max(self.y.abs()) < far {
            return None;
        }
        let action = self.gestures.towards(self.x, self.y).clone();
        (self.x, self.y) = (0, 0);
        // One gesture does one thing, but for what goes on.
        let first = !std::mem::replace(&mut self.done, true);
        (first || action.repeats()).then_some(action)
    }
}

/// How far the hand has to go for a gesture: about 3 mm.
fn far(dpi: Option<u16>) -> i32 {
    (i32::from(dpi.unwrap_or(1000)) * 12 / 100).max(30)
}

struct Keeper {
    shared: Arc<Shared>,
    jobs: Sender<Job>,
    scroller: Sender<i32>,
    notices: Notices,
    alerts: Alerts,
    devices: Vec<PhysicalDevice>,
    mouse: Option<Mouse>,
    asleep: bool,
    searched: Option<Instant>,
    theirs: bool,
    programs_at: Option<Instant>,
    front: Option<String>,
    front_at: Option<Instant>,
    battery_at: Option<Instant>,
    told: Told,
    failed_at: Option<Instant>,
    /// The speed the mouse had.
    base: Option<u16>,
    /// The speed chosen with a button, for as long as this setup lasts.
    speed: Option<u16>,
    setup: Setup,
    values: Option<DpiValues>,
    down: Vec<u16>,
    /// Actions that last until their button is let go.
    holding: Vec<(u16, Action)>,
    moving: Option<Moving>,
    repeating: Option<(u16, Action, Instant)>,
    /// Part of a notch not turned yet.
    rest: i32,
}

/// Whether it is time to do something again; notes that it is done now.
fn due(at: &mut Option<Instant>, every: Duration) -> bool {
    let yes = at.is_none_or(|t| t.elapsed() >= every);
    if yes {
        *at = Some(Instant::now());
    }
    yes
}

impl Keeper {
    fn new(shared: Arc<Shared>, jobs: Sender<Job>, notices: Notices) -> Self {
        Self {
            shared,
            jobs,
            scroller: act::scroller(),
            notices,
            alerts: Alerts::default(),
            devices: Vec::new(),
            mouse: None,
            asleep: false,
            searched: None,
            theirs: false,
            programs_at: None,
            front: None,
            front_at: None,
            battery_at: None,
            told: Told::default(),
            failed_at: None,
            base: None,
            speed: None,
            setup: Setup::default(),
            values: None,
            down: Vec::new(),
            holding: Vec::new(),
            moving: None,
            repeating: None,
            rest: 0,
        }
    }

    fn run(mut self) {
        let shared = self.shared.clone();
        let _watch = device::streamdeck::watch(move || shared.moved.store(true, Ordering::Relaxed));
        while !self.shared.stop.load(Ordering::Relaxed) {
            if self.shared.moved.swap(false, Ordering::Relaxed) {
                self.plugged();
            }
            self.look_around();
            if self.mouse.is_none() {
                if self.may_search() && due(&mut self.searched, SEARCH) {
                    self.search();
                }
                if self.mouse.is_none() {
                    std::thread::sleep(WAIT);
                    continue;
                }
            }
            if let Err(e) = self.turn() {
                tracing::info!(error = %e, "mx vertical: line lost");
                self.lose();
            }
        }
        self.release();
        // The speed chosen for all programs stays in the mouse.
        let speed = self.shared.lock().config.all.dpi.or(self.base);
        if let Err(e) = self.give_back(speed) {
            tracing::warn!(error = %e, "mx vertical: buttons not given back");
        }
    }

    /// Something came or left: the list is read again. A mouse that is
    /// better reached now, or not at all, is looked for anew.
    fn plugged(&mut self) {
        self.devices = hidpp::devices();
        let cable =
            |d: &PhysicalDevice| d.vendor_id == hidpp::VID && WANTED.cable.contains(&d.product_id);
        let better = self.mouse.as_ref().is_some_and(|m| m.way != Way::Cable)
            && self.devices.iter().any(cable);
        if better || self.asleep {
            self.lose();
        }
        self.searched = None;
        self.shared.lock().status.others.clear();
    }

    fn may_search(&self) -> bool {
        self.devices.iter().any(|d| {
            d.vendor_id == hidpp::VID
                && (hidpp::RECEIVERS.contains(&d.product_id)
                    || WANTED.cable.contains(&d.product_id)
                    || WANTED.bluetooth.contains(&d.product_id))
        })
    }

    fn search(&mut self) {
        let mut others = self.shared.lock().status.others.clone();
        let before = others.len();
        let found = Mouse::find(&self.devices, &WANTED, &mut others);
        if others.len() != before {
            self.shared.tell(|s| s.status.others = others);
        }
        match found {
            Ok(Some(mouse)) => {
                tracing::info!(way = ?mouse.way, "mx vertical found");
                self.mouse = Some(mouse);
                self.asleep = false;
                self.told = Told::default();
                self.battery_at = None;
                if let Err(e) = self.meet() {
                    tracing::warn!(error = %e, "mx vertical");
                    self.lose();
                }
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(error = %e, "mx vertical: search"),
        }
    }

    /// Asks a mouse just found what does not change.
    fn meet(&mut self) -> Result<(), hidpp::Error> {
        let Some(mouse) = &mut self.mouse else {
            return Ok(());
        };
        let way = mouse.way;
        let values = mouse.dpi_values()?;
        let dpi = mouse.dpi()?;
        let firmware = mouse.firmware()?;
        let (hosts, here) = mouse.hosts()?.unwrap_or_default();
        self.base = self.base.or(dpi);
        self.values.clone_from(&values);
        let link = self.link();
        self.shared.tell(|s| {
            s.status = Status {
                link,
                way: Some(way),
                firmware,
                values,
                dpi,
                hosts,
                here,
                others: std::mem::take(&mut s.status.others),
                battery: s.status.battery,
                charging: s.status.charging,
            };
        });
        Ok(())
    }

    fn lose(&mut self) {
        self.release();
        self.mouse = None;
        self.asleep = false;
        self.told = Told::default();
        self.shared.tell(|s| s.status.link = Link::Absent);
    }

    /// The link as it is now.
    fn link(&self) -> Link {
        match &self.mouse {
            None => Link::Absent,
            Some(_) if self.asleep => Link::Asleep,
            Some(_) if self.theirs => Link::Theirs,
            Some(_) if !self.shared.lock().config.enabled => Link::Off,
            Some(_) => Link::Ours,
        }
    }

    /// The other programs: Logitech's, and the one in front.
    fn look_around(&mut self) {
        if due(&mut self.programs_at, PROGRAMS) {
            let theirs = !hidpp::other_programs().is_empty();
            if theirs != self.theirs {
                tracing::info!(theirs, "logitech's program");
                self.theirs = theirs;
                // Whoever has it now tells it anew.
                self.release();
                self.told = Told::default();
            }
        }
        if due(&mut self.front_at, FRONT) {
            let alone = self.shared.lock().config.programs.is_empty();
            self.front = if alone { None } else { pc::front_program() };
        }
    }

    /// One round with the mouse.
    fn turn(&mut self) -> Result<(), hidpp::Error> {
        let link = self.link();
        if self.shared.lock().status.link != link {
            tracing::info!(?link, "mx vertical");
            self.shared.tell(|s| s.status.link = link);
        }
        match link {
            Link::Ours => {
                self.choose_setup();
                self.tell_mouse()?;
            }
            Link::Off => {
                self.release();
                self.give_back(self.base)?;
            }
            _ => {}
        }
        if due(&mut self.battery_at, BATTERY) {
            self.ask_state()?;
        }
        let asked = self.shared.lock().go_to.take();
        if let Some(host) = asked {
            self.go_to(host)?;
        }
        self.repeat();
        let wait = if self.repeating.is_some() {
            Duration::from_millis(15)
        } else {
            WAIT
        };
        let Some(mouse) = &mut self.mouse else {
            return Ok(());
        };
        let change = mouse.link_change()?;
        let event = mouse.next(wait)?;
        match change {
            Some(true) => self.awake(),
            Some(false) => {
                self.release();
                self.asleep = true;
            }
            None => {}
        }
        if let Some(event) = event {
            self.hear(event)?;
        }
        Ok(())
    }

    /// It came back, and may have forgotten everything.
    fn awake(&mut self) {
        self.asleep = false;
        self.told = Told::default();
        self.failed_at = None;
        self.battery_at = None;
    }

    fn choose_setup(&mut self) {
        let new = {
            let state = self.shared.lock();
            let new = state.config.for_program(self.front.as_deref());
            if *new == self.setup {
                return;
            }
            new.clone()
        };
        if (new.dpi, new.other_dpi) != (self.setup.dpi, self.setup.other_dpi) {
            self.speed = None;
        }
        self.setup = new;
        self.failed_at = None;
    }

    /// The speed it should have; `None`: its own.
    fn wanted_dpi(&self) -> Option<u16> {
        let near = |dpi| self.values.as_ref().map(|v| v.nearest(dpi));
        let chosen = self.speed.or(self.setup.dpi).and_then(near);
        // Changed before, and no longer wanted.
        chosen.or_else(|| self.told.dpi.and(self.base))
    }

    /// Sends what is not as it should be.
    fn tell_mouse(&mut self) -> Result<(), hidpp::Error> {
        if self.failed_at.is_some_and(|t| t.elapsed() < AGAIN) {
            return Ok(());
        }
        let dpi = self.wanted_dpi();
        let Some(mouse) = &mut self.mouse else {
            return Ok(());
        };
        let mut taken = true;
        for (button, told) in Button::ALL.into_iter().zip(&mut self.told.buttons) {
            let wanted = self.setup.diverted(button);
            if *told != Some(wanted) {
                let done = mouse.divert(button.control(), wanted.0, wanted.1)?;
                *told = done.then_some(wanted);
                taken &= done;
            }
        }
        let wheel = self.setup.takes_wheel();
        if self.told.wheel != Some(wheel) {
            let done = mouse.divert_wheel(wheel)?;
            self.told.wheel = done.then_some(wheel);
            taken &= done;
        }
        if let Some(dpi) = dpi
            && self.told.dpi != Some(dpi)
        {
            let done = mouse.set_dpi(dpi)?;
            self.told.dpi = done.then_some(dpi);
            taken &= done;
            if done {
                self.shared.tell(|s| s.status.dpi = Some(dpi));
            }
        }
        self.failed_at = (!taken).then(Instant::now);
        Ok(())
    }

    /// The buttons and the wheel do their own work again.
    fn give_back(&mut self, dpi: Option<u16>) -> Result<(), hidpp::Error> {
        if self.theirs || self.asleep {
            return Ok(());
        }
        let Some(mouse) = &mut self.mouse else {
            return Ok(());
        };
        for (button, told) in Button::ALL.into_iter().zip(&mut self.told.buttons) {
            if told.is_some_and(|(presses, _)| presses) {
                mouse.divert(button.control(), false, false)?;
            }
            *told = None;
        }
        if self.told.wheel.take() == Some(true) {
            mouse.divert_wheel(false)?;
        }
        if let (Some(told), Some(base)) = (self.told.dpi.take(), dpi)
            && told != base
        {
            mouse.set_dpi(base)?;
        }
        Ok(())
    }

    /// The battery, and the speed, which the mouse can change by itself.
    fn ask_state(&mut self) -> Result<(), hidpp::Error> {
        let Some(mouse) = &mut self.mouse else {
            return Ok(());
        };
        if self.asleep {
            // Its waking up may have been missed.
            if mouse.is_awake()? {
                self.awake();
            }
            return Ok(());
        }
        let Some((percent, charging)) = mouse.battery()? else {
            // Not answered: it rests, unless it only missed the question.
            self.asleep = !mouse.is_awake()?;
            return Ok(());
        };
        let dpi = mouse.dpi()?;
        self.shared.tell(|s| s.status.dpi = dpi.or(s.status.dpi));
        self.battery(percent, charging);
        Ok(())
    }

    fn battery(&mut self, percent: Option<u8>, charging: bool) {
        self.shared.tell(|s| {
            // While it charges it may not know.
            s.status.battery = percent.or(s.status.battery);
            s.status.charging = charging;
        });
        let wanted = self.shared.lock().config.battery_notices;
        if wanted
            && self.notices.on.load(Ordering::Relaxed)
            && let Some(state) = battery::State::new(charging, percent)
        {
            let name = Model::MxVertical.name().to_owned();
            self.alerts.show(&[(name, state)], &self.notices.icon);
        }
    }

    fn go_to(&mut self, host: u8) -> Result<(), hidpp::Error> {
        let (known, here) = {
            let state = self.shared.lock();
            let paired = state.status.hosts.get(usize::from(host));
            (paired.is_some_and(|h| h.paired), state.status.here)
        };
        if !known || host == here {
            return Ok(());
        }
        // The other computer finds it as it was.
        self.release();
        self.give_back(self.base)?;
        if let Some(mouse) = &mut self.mouse {
            mouse.go_to(host)?;
            self.asleep = true;
        }
        Ok(())
    }

    fn hear(&mut self, event: Event) -> Result<(), hidpp::Error> {
        if self.asleep {
            self.awake();
        }
        match event {
            Event::Awake => self.awake(),
            Event::Battery { percent, charging } => self.battery(percent, charging),
            // What another program asked for is for that one.
            _ if self.link() != Link::Ours => {}
            Event::Held(now) => {
                let now: Vec<u16> = now.into_iter().filter(|c| *c != 0).collect();
                let before = std::mem::replace(&mut self.down, now.clone());
                for control in before.iter().filter(|c| !now.contains(c)) {
                    self.let_go(*control)?;
                }
                for control in now.iter().filter(|c| !before.contains(c)) {
                    self.press(*control)?;
                }
            }
            Event::Moved(dx, dy) => {
                let far = far(self.told.dpi.or(self.base));
                let done = self.moving.as_mut().and_then(|m| m.moved(dx, dy, far));
                if let Some(action) = done {
                    self.act(&action)?;
                }
            }
            Event::Turned(notches) => {
                let out = turned(&self.setup, notches, &mut self.rest);
                if self.setup.smooth {
                    let _ = self.scroller.send(out);
                } else if out != 0 {
                    act::turn(out);
                }
            }
        }
        Ok(())
    }

    fn press(&mut self, control: u16) -> Result<(), hidpp::Error> {
        let Some(button) = Button::ALL.into_iter().find(|b| b.control() == control) else {
            return Ok(());
        };
        let action = self.setup.action(button).clone();
        if let Action::Gestures(gestures) = action {
            self.moving = Some(Moving {
                control,
                gestures: *gestures,
                x: 0,
                y: 0,
                done: false,
            });
            return Ok(());
        }
        if act::is_held(&action) {
            let _ = self.jobs.send(Job::Hold(action.clone(), true));
            self.holding.push((control, action));
            return Ok(());
        }
        self.act(&action)?;
        if action.repeats() {
            self.repeating = Some((control, action, Instant::now() + REPEAT[0]));
        }
        Ok(())
    }

    fn let_go(&mut self, control: u16) -> Result<(), hidpp::Error> {
        while let Some(i) = self.holding.iter().position(|(c, _)| *c == control) {
            let (_, action) = self.holding.remove(i);
            let _ = self.jobs.send(Job::Hold(action, false));
        }
        self.repeating.take_if(|(c, ..)| *c == control);
        if let Some(moving) = self.moving.take_if(|m| m.control == control)
            && !moving.done
        {
            self.act(&moving.gestures.click)?;
        }
        Ok(())
    }

    /// Nothing stays pressed when the mouse is no longer heard.
    fn release(&mut self) {
        for (_, action) in self.holding.drain(..) {
            let _ = self.jobs.send(Job::Hold(action, false));
        }
        self.down.clear();
        self.moving = None;
        self.repeating = None;
    }

    fn repeat(&mut self) {
        if let Some((_, action, at)) = &mut self.repeating
            && Instant::now() >= *at
        {
            *at = Instant::now() + REPEAT[1];
            let _ = self.jobs.send(Job::Once(action.clone()));
        }
    }

    fn act(&mut self, action: &Action) -> Result<(), hidpp::Error> {
        match action {
            Action::Usual | Action::Nothing | Action::Gestures(_) => {}
            Action::Speed(how) => {
                let now = self.speed.or(self.setup.dpi).or(self.base);
                self.speed = now.map(|now| speed(*how, now, &self.setup, self.base));
            }
            Action::Computer(host) => self.go_to(*host)?,
            Action::Panel => {
                let at = pointer();
                self.shared.tell(|s| {
                    s.panel = if s.panel.is_some() { None } else { at };
                });
            }
            other => {
                let _ = self.jobs.send(Job::Once(other.clone()));
            }
        }
        Ok(())
    }
}

/// The speed after a press.
fn speed(how: Speed, now: u16, setup: &Setup, base: Option<u16>) -> u16 {
    match how {
        Speed::Up => now.saturating_add(STEP),
        Speed::Down => now.saturating_sub(STEP),
        Speed::Swap if now == setup.other_dpi => setup.dpi.or(base).unwrap_or(now),
        Speed::Swap => setup.other_dpi,
    }
}

/// What a turn of the wheel becomes, in the measure of Windows; `rest` is
/// what is left for the next one.
fn turned(setup: &Setup, notches: i8, rest: &mut i32) -> i32 {
    let way = if setup.inverted { -1 } else { 1 };
    let whole = i32::from(notches) * way * NOTCH * i32::from(setup.scroll);
    if whole.signum() != rest.signum() {
        *rest = 0;
    }
    let whole = whole + *rest;
    *rest = whole % 100;
    whole / 100
}

/// Where the pointer is, in pixels of the screen.
pub fn pointer() -> Option<[i32; 2]> {
    let mut at = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    // SAFETY: a live point to write to.
    let done = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut at) };
    (done != 0).then_some([at.x, at.y])
}

#[cfg(test)]
mod tests {
    use super::super::model::Preset;
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    fn keeper(all: Setup) -> (Keeper, Receiver<Job>) {
        let config = Config {
            all: all.clone(),
            ..Config::default()
        };
        let worker = Worker::idle(egui::Context::default(), config);
        let (jobs, done) = channel();
        let mut keeper = Keeper::new(worker.shared.clone(), jobs, Notices::default());
        keeper.setup = all;
        keeper.base = Some(1000);
        (keeper, done)
    }

    fn done(jobs: &Receiver<Job>) -> Vec<(Action, Option<bool>)> {
        let one = |job| match job {
            Job::Once(a) => (a, None),
            Job::Hold(a, down) => (a, Some(down)),
        };
        jobs.try_iter().map(one).collect()
    }

    #[test]
    fn a_gesture_does_one_thing_and_a_press_without_moving_another() {
        let gestures = Gestures::default();
        let (mut k, jobs) = keeper(Setup {
            top: Action::Gestures(Box::new(gestures.clone())),
            ..Setup::default()
        });
        let top = Button::Top.control();
        k.press(top).unwrap();
        let far = far(k.base) as i16;
        let mut moving = k.moving.take().unwrap();
        assert_eq!(moving.moved(far / 2, 0, far.into()), None);
        assert_eq!(
            moving.moved(far / 2 + 1, 3, far.into()),
            Some(gestures.right.clone())
        );
        assert_eq!(moving.moved(far, 0, far.into()), None, "only once");
        k.moving = Some(moving);
        k.let_go(top).unwrap();
        assert!(done(&jobs).is_empty());
        k.press(top).unwrap();
        k.let_go(top).unwrap();
        assert_eq!(done(&jobs), [(gestures.click, None)]);
    }

    #[test]
    fn what_goes_on_is_done_again_along_the_way() {
        let zoom = Action::Preset(Preset::ZoomIn);
        let mut moving = Moving {
            control: 1,
            gestures: Gestures {
                up: zoom.clone(),
                ..Gestures::default()
            },
            x: 0,
            y: 0,
            done: false,
        };
        assert_eq!(moving.moved(0, -120, 120), Some(zoom.clone()));
        assert_eq!(moving.moved(0, -120, 120), Some(zoom));
    }

    #[test]
    fn a_held_key_is_let_go_when_the_mouse_leaves() {
        use crate::devices::elgato::stream_deck::model::Shortcut;
        let keys = Action::Keys(Shortcut {
            modifiers: 1,
            key: 0,
        });
        let (mut k, jobs) = keeper(Setup {
            back: keys.clone(),
            ..Setup::default()
        });
        k.press(Button::Back.control()).unwrap();
        k.release();
        assert_eq!(
            done(&jobs),
            [(keys.clone(), Some(true)), (keys, Some(false))]
        );
        k.let_go(Button::Back.control()).unwrap();
        assert!(done(&jobs).is_empty());
    }

    #[test]
    fn turns_are_scaled_without_losing_any() {
        let mut setup = Setup {
            inverted: true,
            scroll: 33,
            ..Setup::default()
        };
        let mut rest = 0;
        let sum: i32 = (0..100).map(|_| turned(&setup, 1, &mut rest)).sum();
        assert_eq!(sum, -120 * 33);
        setup = Setup::default();
        rest = 0;
        assert_eq!(turned(&setup, -2, &mut rest), -240);
    }

    #[test]
    fn the_speed_goes_there_and_back() {
        let setup = Setup {
            dpi: Some(1600),
            ..Setup::default()
        };
        let there = speed(Speed::Swap, 1600, &setup, Some(1000));
        assert_eq!(there, 400);
        assert_eq!(speed(Speed::Swap, there, &setup, Some(1000)), 1600);
        let own = Setup::default();
        assert_eq!(speed(Speed::Swap, 400, &own, Some(1000)), 1000);
        assert_eq!(speed(Speed::Down, 100, &own, None), 0);
    }

    #[test]
    fn its_own_speed_comes_back() {
        let (mut k, _jobs) = keeper(Setup::default());
        k.values = Some(DpiValues::Range {
            min: 400,
            max: 4000,
            step: 50,
        });
        assert_eq!(k.wanted_dpi(), None);
        k.setup.dpi = Some(1620);
        assert_eq!(k.wanted_dpi(), Some(1600));
        k.told.dpi = Some(1600);
        k.setup.dpi = None;
        assert_eq!(k.wanted_dpi(), Some(1000));
    }
}
