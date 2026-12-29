//! What the actions do on this PC. They run on a thread of their own, so
//! that a slow one never holds up the mouse; what the mouse itself does
//! (speed, computers) stays with `worker`.

use super::model::{Action, Click, Sideways, Step};
use crate::devices::elgato::stream_deck::pc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    SendInput,
};

/// One notch of a wheel, for Windows.
pub const NOTCH: i32 = 120;

fn send(flags: MOUSE_EVENT_FLAGS, data: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                // Negative turns go as they are.
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    // SAFETY: a live event, with its size.
    if unsafe { SendInput(&[input], size_of::<INPUT>() as i32) } != 1 {
        tracing::debug!("a mouse event was not accepted by Windows");
    }
}

pub fn turn(delta: i32) {
    send(MOUSEEVENTF_WHEEL, delta);
}

fn click(which: Click, down: bool) {
    let either = |a, b| if down { a } else { b };
    match which {
        Click::Left => send(either(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP), 0),
        Click::Right => send(either(MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP), 0),
        Click::Middle => send(either(MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP), 0),
        Click::Back => send(either(MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP), 1),
        Click::Forward => send(either(MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP), 2),
        Click::Double if down => {
            for _ in 0..2 {
                send(MOUSEEVENTF_LEFTDOWN, 0);
                send(MOUSEEVENTF_LEFTUP, 0);
            }
        }
        Click::Double => {}
    }
}

/// Whether it lasts for as long as the button is held.
pub fn is_held(action: &Action) -> bool {
    matches!(action, Action::Click(_) | Action::Keys(_))
}

/// Starts it, or ends one that is held.
fn hold(action: &Action, down: bool) {
    match action {
        Action::Click(which) => click(*which, down),
        Action::Keys(keys) => pc::shortcut(*keys, down),
        _ => {}
    }
}

/// Does it once.
fn once(action: &Action) -> Result<(), String> {
    match action {
        Action::Click(_) | Action::Keys(_) => {
            hold(action, true);
            std::thread::sleep(Duration::from_millis(20));
            hold(action, false);
        }
        Action::Preset(preset) => match preset.keys() {
            Some(keys) => pc::tap(keys),
            None => {
                // SAFETY: plain call.
                unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() };
            }
        },
        Action::Media(media) => pc::media(*media),
        Action::Scroll(side) => {
            let delta = match side {
                Sideways::Left => -NOTCH,
                Sideways::Right => NOTCH,
            };
            send(MOUSEEVENTF_HWHEEL, delta);
        }
        Action::App { id, exe, .. } => pc::open_app(id, exe, true)?,
        Action::File(path) => pc::open(path, "")?,
        Action::Website(url) => pc::website(url, true)?,
        Action::Text(text) => pc::paste_text(text),
        Action::Sequence(steps) => {
            for step in steps {
                match step {
                    Step::Do(action) => once(action)?,
                    Step::Wait(ms) => {
                        std::thread::sleep(Duration::from_millis((*ms).min(60_000).into()));
                    }
                }
            }
        }
        Action::Usual
        | Action::Nothing
        | Action::Speed(_)
        | Action::Gestures(_)
        | Action::Panel
        | Action::Computer(_) => {}
    }
    Ok(())
}

pub enum Job {
    Once(Action),
    Hold(Action, bool),
}

/// The thread of the actions; what goes wrong is told in words.
pub fn start(failed: impl Fn(String) + Send + Sync + 'static) -> Sender<Job> {
    let (tx, jobs) = channel();
    let failed = Arc::new(failed);
    std::thread::spawn(move || {
        for job in jobs {
            match job {
                Job::Once(action) if is_slow(&action) => {
                    let failed = failed.clone();
                    std::thread::spawn(move || {
                        pc::start_thread();
                        if let Err(e) = once(&action) {
                            failed(e);
                        }
                    });
                }
                Job::Once(action) => {
                    if let Err(e) = once(&action) {
                        failed(e);
                    }
                }
                Job::Hold(action, down) => hold(&action, down),
            }
        }
    });
    tx
}

/// The clicks that come after do not wait for it.
fn is_slow(action: &Action) -> bool {
    matches!(
        action,
        Action::App { .. }
            | Action::File(_)
            | Action::Website(_)
            | Action::Text(_)
            | Action::Sequence(_)
    )
}

/// How much of a turn is left goes out at each step.
fn piece(left: i32) -> i32 {
    let part = left / 6;
    if part == 0 {
        left.signum() * left.abs().min(4)
    } else {
        part
    }
}

/// The thread of the smooth scrolling: turns go out a little at a time.
pub fn scroller() -> Sender<i32> {
    let (tx, turns) = channel();
    std::thread::spawn(move || glide(&turns));
    tx
}

fn glide(turns: &Receiver<i32>) {
    let mut left = 0i32;
    loop {
        let more = if left == 0 {
            turns.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            turns.recv_timeout(Duration::from_millis(8))
        };
        match more {
            // The other way: what was left is given up.
            Ok(new) if new.signum() != left.signum() => left = new,
            Ok(new) => left += new,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = piece(left);
        if now != 0 {
            turn(now);
            left -= now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_goes_out_whole() {
        for whole in [NOTCH, -NOTCH, 3 * NOTCH, 1, -5] {
            let (mut left, mut steps) = (whole, 0);
            while left != 0 {
                let now = piece(left);
                assert_eq!(now.signum(), whole.signum());
                left -= now;
                steps += 1;
                assert!(steps < 60);
            }
        }
    }
}
