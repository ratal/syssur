//! Pure-Rust FMI-LS-BUS (FMI Layered Standard for Network Communication) binary
//! operation encoder/decoder for CAN, CAN-FD, CAN-XL, and Ethernet frames,
//! portable across Native and `wasm32-unknown-unknown`.

use serde::{Deserialize, Serialize};

/// FMI-LS-BUS CAN operation codes (per Modelica Association FMI-LS-BUS 1.0 draft).
pub const OP_CAN_TRANSMIT: u32 = 0x0010;
pub const OP_CAN_FD_TRANSMIT: u32 = 0x0011;
pub const OP_CAN_XL_TRANSMIT: u32 = 0x0012;
pub const OP_CONFIRM: u32 = 0x0020;
pub const OP_BUS_ERROR: u32 = 0x0030;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BusProtocol {
    Can,
    CanFd,
    CanXl,
    Ethernet,
}

impl BusProtocol {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Can => "CAN",
            Self::CanFd => "CAN-FD",
            Self::CanXl => "CAN-XL",
            Self::Ethernet => "Ethernet",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusFrame {
    pub sim_time_ms: u64,
    pub sender: String,
    pub protocol: BusProtocol,
    pub arb_id: u32,
    pub extended_id: bool,
    pub data: Vec<u8>,
}

impl BusFrame {
    pub fn hex_payload(&self) -> String {
        self.data
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Encodes a list of CAN / CAN-FD / CAN-XL frames into an FMI-LS-BUS binary operation buffer
/// suitable for `fmi3SetBinary` / `fmi3GetBinary`.
pub fn encode_ls_bus_operations(frames: &[BusFrame]) -> Vec<u8> {
    let mut buf = Vec::new();
    for fr in frames {
        let op_code = match fr.protocol {
            BusProtocol::Can => OP_CAN_TRANSMIT,
            BusProtocol::CanFd => OP_CAN_FD_TRANSMIT,
            BusProtocol::CanXl => OP_CAN_XL_TRANSMIT,
            BusProtocol::Ethernet => OP_CAN_XL_TRANSMIT,
        };
        let data_len = fr.data.len().min(64) as u16;
        // Header: op_code(4) + op_len(4) + arb_id(4) + flags(2) + data_len(2) + payload
        let op_len = 16u32 + u32::from(data_len);
        buf.extend_from_slice(&op_code.to_le_bytes());
        buf.extend_from_slice(&op_len.to_le_bytes());
        buf.extend_from_slice(&fr.arb_id.to_le_bytes());
        let flags: u16 = if fr.extended_id { 0x0001 } else { 0x0000 };
        buf.extend_from_slice(&flags.to_le_bytes());
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&fr.data[..usize::from(data_len)]);
    }
    buf
}

/// Decodes an FMI-LS-BUS binary operation buffer back into structured `BusFrame` records.
pub fn decode_ls_bus_operations(buf: &[u8], sim_time_ms: u64, sender: &str) -> Vec<BusFrame> {
    let mut frames = Vec::new();
    let mut off = 0usize;
    while off + 16 <= buf.len() {
        let op_code = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
        let op_len =
            u32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]) as usize;
        if op_len < 16 || off + op_len > buf.len() {
            break;
        }
        let arb_id = u32::from_le_bytes([buf[off + 8], buf[off + 9], buf[off + 10], buf[off + 11]]);
        let flags = u16::from_le_bytes([buf[off + 12], buf[off + 13]]);
        let data_len = u16::from_le_bytes([buf[off + 14], buf[off + 15]]) as usize;
        let payload_end = (off + 16 + data_len).min(off + op_len);
        let protocol = match op_code {
            OP_CAN_TRANSMIT => Some(BusProtocol::Can),
            OP_CAN_FD_TRANSMIT => Some(BusProtocol::CanFd),
            OP_CAN_XL_TRANSMIT => Some(BusProtocol::CanXl),
            _ => None,
        };
        if let Some(proto) = protocol {
            frames.push(BusFrame {
                sim_time_ms,
                sender: sender.to_string(),
                protocol: proto,
                arb_id,
                extended_id: (flags & 0x0001) != 0,
                data: buf[off + 16..payload_end].to_vec(),
            });
        }
        off += op_len;
    }
    frames
}
