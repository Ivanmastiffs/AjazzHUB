//! Family B transaction: START → command → data → COMMIT → FINISH.

use crate::frame::{Ack, Packet, ack, control, op};
use crate::transport::{Transport, TransportError};
use std::time::Duration;

/// Timing parameters (PROTOCOL_REPORT §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Pause after each write and after each read (`cmd_delaytime`, 35 ms).
    pub settle: Duration,
    /// Extra polling while the reply is still the echo (status 00).
    pub ack_poll: Duration,
    /// Give up waiting for a status after this long (one source saw 220 ms).
    pub ack_timeout: Duration,
    /// Timeout for each TFT chunk ACK (official app: 1 s; firmware watchdog 2 s).
    pub tft_ack_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            settle: Duration::from_millis(35),
            ack_poll: Duration::from_millis(20),
            ack_timeout: Duration::from_millis(300),
            tft_ack_timeout: Duration::from_millis(1000),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("command 0x{op:02x} rejected with status 0x{status:02x}")]
    Rejected { op: u8, status: u8 },
    #[error("no acknowledgement for command 0x{op:02x}")]
    NoAck { op: u8 },
    /// The 2.4 GHz receiver answered `55 FC`: no keyboard is linked to it.
    #[error("la tastiera non è collegata al ricevitore 2.4 GHz: accendila o premi un tasto")]
    NotLinked,
    #[error("TFT chunk {index} not acknowledged")]
    TftChunk { index: usize },
    #[error("invalid data: {0}")]
    Invalid(String),
    #[error("operation not available: {0}")]
    NotSupported(&'static str),
    #[error("{first}; FINISH also failed: {finish}")]
    FinishFailed {
        first: Box<ProtocolError>,
        finish: Box<ProtocolError>,
    },
}

/// Writes a payload, waits, reads the reply, waits (vendor pacing).
pub fn exchange<T: Transport + ?Sized>(
    t: &mut T,
    payload: &Packet,
    timing: &Timing,
) -> Result<Packet, ProtocolError> {
    t.set_feature(payload)?;
    t.pause(timing.settle);
    let reply = t.get_feature()?;
    t.pause(timing.settle);
    Ok(reply)
}

/// Sends a control packet and waits for status `01`.
pub fn command<T: Transport + ?Sized>(
    t: &mut T,
    opcode: u8,
    sub: u8,
    value: u16,
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let mut reply = exchange(t, &control(opcode, sub, value), timing)?;
    let mut waited = Duration::ZERO;
    loop {
        match ack(&reply, opcode) {
            Ack::Accepted => return Ok(()),
            Ack::Rejected(status) => return Err(ProtocolError::Rejected { op: opcode, status }),
            Ack::Pending | Ack::Unrelated if waited < timing.ack_timeout => {
                t.pause(timing.ack_poll);
                waited += timing.ack_poll;
                reply = t.get_feature()?;
            }
            _ => return Err(ProtocolError::NoAck { op: opcode }),
        }
    }
}

/// Raw data blocks: written and read back (echo), no status check.
pub fn data<T: Transport + ?Sized>(
    t: &mut T,
    blocks: &[Packet],
    timing: &Timing,
) -> Result<(), ProtocolError> {
    for b in blocks {
        exchange(t, b, timing)?;
    }
    Ok(())
}

/// Runs `body` inside START(flag) … COMMIT, then always sends FINISH(flag).
/// COMMIT is skipped if `body` fails, so a broken transfer is never saved.
pub fn transaction<T, F>(t: &mut T, flag: u8, timing: &Timing, body: F) -> Result<(), ProtocolError>
where
    T: Transport + ?Sized,
    F: FnOnce(&mut T) -> Result<(), ProtocolError>,
{
    let result = command(t, op::START, 0, u16::from(flag), timing)
        .and_then(|()| body(t))
        .and_then(|()| command(t, op::COMMIT, 0, 0, timing));
    let finish = command(t, op::FINISH, 0, u16::from(flag), timing);
    match (result, finish) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(e), Ok(())) => Err(e),
        (Ok(()), Err(f)) => Err(f),
        (Err(e), Err(f)) => Err(ProtocolError::FinishFailed {
            first: Box::new(e),
            finish: Box::new(f),
        }),
    }
}

/// Common shape: START, command with block count, raw blocks, COMMIT, FINISH.
pub fn write_blocks<T: Transport + ?Sized>(
    t: &mut T,
    flag: u8,
    opcode: u8,
    sub: u8,
    blocks: &[Packet],
    timing: &Timing,
) -> Result<(), ProtocolError> {
    let count = u16::try_from(blocks.len())
        .map_err(|_| ProtocolError::Invalid("too many blocks".into()))?;
    transaction(t, flag, timing, |t| {
        command(t, opcode, sub, count, timing)?;
        data(t, blocks, timing)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MockTransport;

    fn fast() -> Timing {
        Timing {
            settle: Duration::ZERO,
            ack_poll: Duration::from_millis(10),
            ack_timeout: Duration::from_millis(30),
            tft_ack_timeout: Duration::ZERO,
        }
    }

    #[test]
    fn full_transaction_order() {
        let mut t = MockTransport::new();
        write_blocks(&mut t, 1, op::CLOCK, 0, &[[7u8; 64]], &fast()).unwrap();
        assert_eq!(
            t.control_ops(),
            [op::START, op::CLOCK, op::COMMIT, op::FINISH]
        );
        let sent = t.sent_features();
        assert_eq!(sent[0][8], 1, "START flag");
        assert_eq!(sent[1][8], 1, "block count");
        assert_eq!(sent[2], [7u8; 64]);
        assert_eq!(sent[3][8], 0, "COMMIT value");
    }

    #[test]
    fn rejected_command_skips_commit_but_finishes() {
        let mut t = MockTransport::new();
        t.reply_status(op::START, 1);
        t.reply_status(op::CLOCK, 0xFF);
        let err = write_blocks(&mut t, 1, op::CLOCK, 0, &[[0; 64]], &fast()).unwrap_err();
        assert_eq!(
            err,
            ProtocolError::Rejected {
                op: op::CLOCK,
                status: 0xFF
            }
        );
        assert_eq!(t.control_ops(), [op::START, op::CLOCK, op::FINISH]);
    }

    #[test]
    fn pending_echo_is_polled_until_accepted() {
        let mut t = MockTransport::new();
        t.reply_status(op::START, 0);
        t.reply_status(op::START, 0);
        t.reply_status(op::START, 1);
        command(&mut t, op::START, 0, 1, &fast()).unwrap();
    }

    #[test]
    fn endless_echo_times_out() {
        let mut t = MockTransport::new();
        for _ in 0..10 {
            t.reply_status(op::START, 0);
        }
        assert_eq!(
            command(&mut t, op::START, 0, 1, &fast()),
            Err(ProtocolError::NoAck { op: op::START })
        );
    }

    #[test]
    fn transport_failure_still_attempts_finish() {
        let mut t = MockTransport::new();
        t.fail_set_feature_at = Some(2); // the data block
        let err = write_blocks(&mut t, 1, op::CLOCK, 0, &[[1; 64]], &fast()).unwrap_err();
        assert!(matches!(err, ProtocolError::Transport(_)));
        assert!(t.finished());
        assert!(!t.control_ops().contains(&op::COMMIT));
    }
}
