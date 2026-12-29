//! Transport abstraction and the two non-hardware implementations.

use crate::frame::{PAYLOAD_LEN, Packet, op};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    #[error("I/O error: {0}")]
    Io(String),
    #[error("timeout waiting for the device")]
    Timeout,
    #[error("channel not available: {0}")]
    NoChannel(&'static str),
}

/// The channels of a family B keyboard: feature reports on the command
/// collection (`0xFF13`) and output/input reports on the TFT collection (`0xFF68`).
pub trait Transport {
    fn set_feature(&mut self, payload: &Packet) -> Result<(), TransportError>;
    fn get_feature(&mut self) -> Result<Packet, TransportError>;
    /// Sends one TFT data chunk (the transport prepends the report ID).
    fn write_output(&mut self, chunk: &[u8]) -> Result<(), TransportError>;
    /// Reads one input report from the TFT channel; `Timeout` if none arrives.
    fn read_input(&mut self, timeout: Duration) -> Result<Vec<u8>, TransportError>;
    /// Waits between reports (real sleep on hardware, recorded elsewhere).
    fn pause(&mut self, duration: Duration);
}

/// One recorded transport action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxRecord {
    SetFeature(Packet),
    GetFeature(Packet),
    WriteOutput(Vec<u8>),
    ReadInput(Vec<u8>),
    Pause(Duration),
}

impl TxRecord {
    /// One-line description for logs and the dry-run view.
    pub fn describe(&self) -> String {
        use crate::frame::hex;
        match self {
            TxRecord::SetFeature(p) => format!("→ feature  {}", hex(trim(p))),
            TxRecord::GetFeature(p) => format!("← feature  {}", hex(trim(p))),
            TxRecord::WriteOutput(d) => {
                format!("→ output   {} B: {} …", d.len(), hex(&d[..d.len().min(16)]))
            }
            TxRecord::ReadInput(d) => format!("← input    {}", hex(&d[..d.len().min(16)])),
            TxRecord::Pause(d) => format!("   pausa {} ms", d.as_millis()),
        }
    }
}

/// Trailing zeros removed (keeps at least 4 bytes) for readability.
fn trim(p: &Packet) -> &[u8] {
    let end = p.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    &p[..end.max(4)]
}

/// Dry run: records everything, sends nothing, answers like a healthy keyboard.
#[derive(Debug, Default)]
pub struct RecordingTransport {
    pub log: Vec<TxRecord>,
    last: Option<Packet>,
}

impl RecordingTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Payloads that would have been written, in order.
    pub fn sent_features(&self) -> Vec<Packet> {
        self.log
            .iter()
            .filter_map(|r| match r {
                TxRecord::SetFeature(p) => Some(*p),
                _ => None,
            })
            .collect()
    }
}

impl Transport for RecordingTransport {
    fn set_feature(&mut self, payload: &Packet) -> Result<(), TransportError> {
        self.log.push(TxRecord::SetFeature(*payload));
        self.last = Some(*payload);
        Ok(())
    }

    fn get_feature(&mut self) -> Result<Packet, TransportError> {
        // A control packet is acknowledged with status 01; data blocks are echoed.
        let mut reply = self.last.unwrap_or([0; PAYLOAD_LEN]);
        if reply[0] == 0x04 && reply[1] != 0 {
            reply[3] = 0x01;
        }
        self.log.push(TxRecord::GetFeature(reply));
        Ok(reply)
    }

    fn write_output(&mut self, chunk: &[u8]) -> Result<(), TransportError> {
        self.log.push(TxRecord::WriteOutput(chunk.to_vec()));
        Ok(())
    }

    fn read_input(&mut self, _timeout: Duration) -> Result<Vec<u8>, TransportError> {
        // Simulate the TFT chunk ACK only right after a chunk write.
        if matches!(self.log.last(), Some(TxRecord::WriteOutput(_))) {
            let mut ack = vec![0u8; 64];
            ack[..3].copy_from_slice(&[0x01, 0x5A, 0x02]);
            self.log.push(TxRecord::ReadInput(ack.clone()));
            Ok(ack)
        } else {
            Err(TransportError::Timeout)
        }
    }

    fn pause(&mut self, duration: Duration) {
        self.log.push(TxRecord::Pause(duration));
    }
}

/// Scripted transport for tests: replies are queued; when the queue is empty
/// it answers like [`RecordingTransport`].
#[derive(Debug, Default)]
pub struct MockTransport {
    pub log: Vec<TxRecord>,
    pub feature_replies: VecDeque<Result<Packet, TransportError>>,
    pub input_replies: VecDeque<Result<Vec<u8>, TransportError>>,
    /// Fail the n-th `set_feature` call (0-based).
    pub fail_set_feature_at: Option<usize>,
    set_calls: usize,
    last: Option<Packet>,
}

impl MockTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues a reply `04 <op> 00 <status>`.
    pub fn reply_status(&mut self, op: u8, status: u8) {
        let mut p = [0u8; PAYLOAD_LEN];
        p[0] = 0x04;
        p[1] = op;
        p[3] = status;
        self.feature_replies.push_back(Ok(p));
    }

    pub fn sent_features(&self) -> Vec<Packet> {
        self.log
            .iter()
            .filter_map(|r| match r {
                TxRecord::SetFeature(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    /// Opcodes of the control packets sent, in order (`04 <op>` only).
    pub fn control_ops(&self) -> Vec<u8> {
        self.sent_features()
            .iter()
            .filter(|p| p[0] == 0x04 && p[1] != 0)
            .map(|p| p[1])
            .collect()
    }

    pub fn finished(&self) -> bool {
        self.control_ops().last() == Some(&op::FINISH)
    }
}

impl Transport for MockTransport {
    fn set_feature(&mut self, payload: &Packet) -> Result<(), TransportError> {
        let n = self.set_calls;
        self.set_calls += 1;
        if self.fail_set_feature_at == Some(n) {
            return Err(TransportError::Io("simulated write failure".into()));
        }
        self.log.push(TxRecord::SetFeature(*payload));
        self.last = Some(*payload);
        Ok(())
    }

    fn get_feature(&mut self) -> Result<Packet, TransportError> {
        let reply = match self.feature_replies.pop_front() {
            Some(r) => r?,
            None => {
                let mut r = self.last.unwrap_or([0; PAYLOAD_LEN]);
                if r[0] == 0x04 && r[1] != 0 {
                    r[3] = 0x01;
                }
                r
            }
        };
        self.log.push(TxRecord::GetFeature(reply));
        Ok(reply)
    }

    fn write_output(&mut self, chunk: &[u8]) -> Result<(), TransportError> {
        self.log.push(TxRecord::WriteOutput(chunk.to_vec()));
        Ok(())
    }

    fn read_input(&mut self, _timeout: Duration) -> Result<Vec<u8>, TransportError> {
        let r = self.input_replies.pop_front().unwrap_or_else(|| {
            if matches!(self.log.last(), Some(TxRecord::WriteOutput(_))) {
                let mut ack = vec![0u8; 64];
                ack[..3].copy_from_slice(&[0x01, 0x5A, 0x02]);
                Ok(ack)
            } else {
                Err(TransportError::Timeout)
            }
        });
        if let Ok(d) = &r {
            self.log.push(TxRecord::ReadInput(d.clone()));
        }
        r
    }

    fn pause(&mut self, duration: Duration) {
        self.log.push(TxRecord::Pause(duration));
    }
}
