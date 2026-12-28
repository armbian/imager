// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! QDL device detection: scans for Qualcomm EDL-mode devices (VID 0x05c6, PID 0x9008) via the nusb
//! pure-Rust USB library. Cross-platform: Linux (usbfs), macOS (IOKit), Windows (WinUSB).

use nusb::MaybeFuture;

use super::{
    QdlDevice, EDL_PID, EDL_RAMDUMP_PID, QDL_PATH_PREFIX, QUALCOMM_VID, TAG_QDL_DEVICE_NOT_FOUND,
    TAG_QDL_MULTIPLE_DEVICES,
};
use crate::devices::TAG_INVALID_PATH;
use crate::log_debug;

const PRODUCT_SN_MARKER: &str = "_SN:";

/// Device path identifying one EDL device; matched byte-for-byte when flashing.
pub fn qdl_device_path(bus_id: &str, device_address: u8) -> String {
    format!("{QDL_PATH_PREFIX}{bus_id}/{device_address}")
}

/// Detect connected Qualcomm devices in EDL (Emergency Download) mode over USB
pub fn get_qdl_devices() -> Result<Vec<QdlDevice>, String> {
    let devices: Vec<QdlDevice> = nusb::list_devices()
        .wait()
        .map_err(|e| format!("Failed to enumerate USB devices: {}", e))?
        .filter(|dev| dev.vendor_id() == QUALCOMM_VID && dev.product_id() == EDL_PID)
        .map(|dev| {
            let serial = dev.serial_number().unwrap_or("").to_string();
            let bus_id = dev.bus_id().to_string();
            let addr = dev.device_address();

            QdlDevice {
                path: qdl_device_path(&bus_id, addr),
                serial,
                bus_id: bus_id.clone(),
                device_address: addr,
                description: format!("Qualcomm EDL Device (Bus {} Addr {})", bus_id, addr),
            }
        })
        .collect();

    log_debug!("qdl::detect", "Found {} EDL device(s)", devices.len());

    Ok(devices)
}

/// A USB device qdlrs may open, as its own selection logic sees it.
#[derive(Debug, Clone)]
pub(crate) struct EdlCandidate {
    pub path: String,
    pub product: Option<String>,
}

/// Same filter as qdlrs `setup_usb_device`: Qualcomm VID with the EDL or ramdump PID.
fn edl_candidates() -> Result<Vec<EdlCandidate>, String> {
    Ok(nusb::list_devices()
        .wait()
        .map_err(|e| format!("Failed to enumerate USB devices: {}", e))?
        .filter(|dev| {
            dev.vendor_id() == QUALCOMM_VID
                && [EDL_PID, EDL_RAMDUMP_PID].contains(&dev.product_id())
        })
        .map(|dev| EdlCandidate {
            path: qdl_device_path(dev.bus_id(), dev.device_address()),
            product: dev.product_string().map(str::to_string),
        })
        .collect())
}

/// The serial qdlrs matches on: the whole tail after the first `_SN:` of the product string.
fn product_sn(product: &str) -> Option<&str> {
    product
        .find(PRODUCT_SN_MARKER)
        .map(|i| &product[i + PRODUCT_SN_MARKER.len()..])
}

/// Serial that makes qdlrs open exactly the device at `path`; None only when it is the sole candidate.
pub(crate) fn select_edl_serial(
    path: &str,
    candidates: &[EdlCandidate],
) -> Result<Option<String>, String> {
    if !path.starts_with(QDL_PATH_PREFIX) {
        return Err(format!(
            "{TAG_INVALID_PATH} {path:?} is not an EDL device path"
        ));
    }

    let matches: Vec<&EdlCandidate> = candidates.iter().filter(|c| c.path == path).collect();
    let selected = match matches.as_slice() {
        [] => {
            return Err(format!(
                "{TAG_QDL_DEVICE_NOT_FOUND} {path:?} is not a connected EDL device"
            ))
        }
        [one] => *one,
        many => {
            return Err(format!(
                "{TAG_QDL_MULTIPLE_DEVICES} {path:?} matches {} EDL devices",
                many.len()
            ))
        }
    };

    let sn = selected
        .product
        .as_deref()
        .and_then(product_sn)
        .filter(|sn| !sn.is_empty());

    if candidates.len() == 1 {
        return Ok(sn.map(str::to_string));
    }

    let ambiguous = || {
        format!(
            "{TAG_QDL_MULTIPLE_DEVICES} {} EDL devices connected and {path:?} cannot be told apart by serial",
            candidates.len()
        )
    };
    let sn = sn.ok_or_else(ambiguous)?;

    // qdlrs opens the first serial match, so a board that cannot be told apart is refused.
    for other in candidates.iter().filter(|c| !std::ptr::eq(*c, selected)) {
        if let Some(product) = other.product.as_deref() {
            match product_sn(product) {
                Some(other_sn) if !other_sn.eq_ignore_ascii_case(sn) => {}
                _ => return Err(ambiguous()),
            }
        }
    }

    Ok(Some(sn.to_string()))
}

/// Scan now and pick the serial for `path`; call right before connecting.
pub(crate) fn resolve_edl_serial(path: &str) -> Result<Option<String>, String> {
    select_edl_serial(path, &edl_candidates()?)
}

#[cfg(test)]
#[path = "../../../tests/backend/qdl/detect.rs"]
mod tests;
