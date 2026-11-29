// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use std::{error::Error, fmt};

use qdl::{find_error, is_usb_disconnect, FirehoseNak, NakStage};

use super::{QDL_CANCELLED_ERROR, TAG_QDL_DISCONNECTED};

#[derive(Debug)]
pub(super) struct CancelledRead;

impl fmt::Display for CancelledRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(QDL_CANCELLED_ERROR)
    }
}

impl Error for CancelledRead {}

#[derive(Debug)]
pub(super) struct WriteFailure {
    pub message: String,
    pub idle: bool,
    pub nak: Option<NakStage>,
}

impl WriteFailure {
    pub fn protocol(context: &str, error: &(dyn Error + 'static)) -> Self {
        if find_error::<CancelledRead>(error).is_some() {
            return Self {
                message: QDL_CANCELLED_ERROR.to_string(),
                idle: false,
                nak: None,
            };
        }
        let details = std::iter::successors(Some(error), |&e| e.source())
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(": ")
            .replace(TAG_QDL_DISCONNECTED, "");
        let disconnected = is_usb_disconnect(error);
        let nak = find_error::<FirehoseNak>(error);
        Self {
            message: if disconnected {
                format!("{TAG_QDL_DISCONNECTED} {context}: {details}")
            } else {
                format!("{context}: {details}")
            },
            idle: !disconnected && nak.is_some_and(|nak| nak.idle),
            nak: nak.map(|nak| nak.stage),
        }
    }
}

impl From<String> for WriteFailure {
    fn from(message: String) -> Self {
        Self {
            message: message.replace(TAG_QDL_DISCONNECTED, ""),
            idle: true,
            nak: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nusb::transfer::TransferError;
    use std::io;

    #[test]
    fn only_a_typed_transport_disconnect_is_tagged() {
        for err in [
            io::Error::from(TransferError::Stall),
            io::Error::from(TransferError::Cancelled),
            io::Error::from(TransferError::Fault),
            io::Error::from(TransferError::Unknown(0xe000_02ed)),
            io::Error::from(io::ErrorKind::ConnectionAborted),
            io::Error::from(io::ErrorKind::TimedOut),
            io::Error::other("Error sending ZLP [QDL_DISCONNECTED]"),
        ] {
            let failure = WriteFailure::protocol("Write failed", &err);
            assert!(!failure.message.contains(TAG_QDL_DISCONNECTED));
            assert!(!failure.idle);
        }
        let error = io::Error::from(TransferError::Disconnected);
        let failure = WriteFailure::protocol("Write failed", &error);
        assert!(failure.message.starts_with(TAG_QDL_DISCONNECTED));
        assert!(!failure.idle);
    }

    #[test]
    fn actual_cancellation_and_nak_keep_their_own_wire_policy() {
        let cancelled = WriteFailure::protocol("Write failed", &io::Error::other(CancelledRead));
        assert_eq!(cancelled.message, QDL_CANCELLED_ERROR);
        assert!(!cancelled.idle);
        for stage in [NakStage::Program, NakStage::EndOfWrite, NakStage::Command] {
            for idle in [true, false] {
                let nak = FirehoseNak { stage, idle };
                let failure = WriteFailure::protocol("Write failed", &nak);
                assert_eq!(failure.nak, Some(stage));
                assert_eq!(failure.idle, idle);
            }
        }
    }
}
