// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! QDL device detection: scans for Qualcomm EDL-mode devices (VID 0x05c6, PID 0x9008) via the nusb
//! pure-Rust USB library. Cross-platform: Linux (usbfs), macOS (IOKit), Windows (WinUSB).

use nusb::{DeviceInfo, MaybeFuture};

use super::{EdlObstacle, QdlDevice, EDL_PID, EDL_RAMDUMP_PID, QDL_PATH_PREFIX, QUALCOMM_VID};
#[cfg(target_os = "windows")]
use crate::config::devices::DEVICE_LIST_ATTEMPTS;
use crate::devices::invalid_path_error;
use crate::errors::{AppError, ErrorCode};
use crate::log_debug;
#[cfg(target_os = "windows")]
use crate::log_warn;

const PRODUCT_SN_MARKER: &str = "_SN:";

/// Device path identifying one EDL device; matched byte-for-byte when flashing.
pub fn qdl_device_path(bus_id: &str, device_address: u8) -> String {
    format!("{QDL_PATH_PREFIX}{bus_id}/{device_address}")
}

/// The only two drivers nusb claims an interface through. Behind usbccgp each interface has its own, so only opening it tells.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_usable_driver(driver: Option<&str>) -> bool {
    driver.is_some_and(|name| {
        ["winusb", "usbccgp"]
            .iter()
            .any(|usable| name.eq_ignore_ascii_case(usable))
    })
}

#[cfg(target_os = "windows")]
fn obstacle(device: &DeviceInfo) -> Option<EdlObstacle> {
    (!is_usable_driver(device.driver())).then_some(EdlObstacle::Driver)
}

#[cfg(target_os = "linux")]
fn obstacle(device: &DeviceInfo) -> Option<EdlObstacle> {
    super::access::obstacle(device.busnum(), device.device_address())
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn obstacle(_device: &DeviceInfo) -> Option<EdlObstacle> {
    None
}

/// nusb lists a device only once Windows has started it, and without a driver Windows never does.
#[cfg(target_os = "windows")]
fn connected_instances() -> Vec<String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_GETIDLIST_FILTER_ENUMERATOR,
        CM_GETIDLIST_FILTER_PRESENT, CR_BUFFER_SMALL, CR_SUCCESS,
    };

    let filter: Vec<u16> = format!("USB\\VID_{QUALCOMM_VID:04X}&PID_{EDL_PID:04X}\0")
        .encode_utf16()
        .collect();
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut result = CR_BUFFER_SMALL;
    for _ in 0..DEVICE_LIST_ATTEMPTS {
        let mut len = 0;
        // SAFETY: the filter ends with a zero and both pointers outlive the calls.
        result = unsafe { CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), flags) };
        if result != CR_SUCCESS {
            break;
        }
        let mut ids = vec![0u16; len as usize];
        // SAFETY: the buffer holds the length passed with it.
        result = unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), ids.as_mut_ptr(), len, flags) };
        match result {
            CR_SUCCESS => return split_ids(&ids),
            // A device was plugged in between the two calls.
            CR_BUFFER_SMALL => continue,
            _ => break,
        }
    }
    log_warn!(
        "qdl::detect",
        "Windows did not list the EDL boards without a driver, code {result}"
    );
    Vec::new()
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn split_ids(ids: &[u16]) -> Vec<String> {
    ids.split(|unit| *unit == 0)
        .filter(|id| !id.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The boards Windows sees and nusb does not. They have no USB address, so nothing can ever be written to them.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn boards_without_driver(connected: &[String], listed: &[String]) -> Vec<QdlDevice> {
    connected
        .iter()
        .filter(|id| !listed.iter().any(|known| known.eq_ignore_ascii_case(id)))
        .map(|id| QdlDevice {
            path: format!("{QDL_PATH_PREFIX}{id}"),
            serial: String::new(),
            bus_id: String::new(),
            device_address: 0,
            description: "Qualcomm EDL Device".to_string(),
            obstacle: Some(EdlObstacle::Driver),
        })
        .collect()
}

/// Fails without a code: the list of the boards asks too, and `QDL_ERROR` speaks of a flash.
fn usb_devices() -> Result<impl Iterator<Item = DeviceInfo>, AppError> {
    nusb::list_devices().wait().map_err(|e| {
        AppError::new(ErrorCode::Unknown, e).context("Failed to enumerate USB devices")
    })
}

fn edl_boards() -> Result<Vec<DeviceInfo>, AppError> {
    Ok(usb_devices()?
        .filter(|dev| dev.vendor_id() == QUALCOMM_VID && dev.product_id() == EDL_PID)
        .collect())
}

#[cfg(target_os = "linux")]
pub fn allow_access() -> Result<bool, AppError> {
    super::access::allow(|| {
        Ok(edl_boards()?
            .iter()
            .map(|dev| (dev.busnum(), dev.device_address()))
            .collect())
    })
}

/// Detect connected Qualcomm devices in EDL (Emergency Download) mode over USB
pub fn get_qdl_devices() -> Result<Vec<QdlDevice>, AppError> {
    let boards = edl_boards()?;
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut devices: Vec<QdlDevice> = boards
        .iter()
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
                obstacle: obstacle(dev),
            }
        })
        .collect();

    #[cfg(target_os = "windows")]
    {
        let listed: Vec<String> = boards
            .iter()
            .map(|dev| dev.instance_id().to_string_lossy().into_owned())
            .collect();
        devices.extend(boards_without_driver(&connected_instances(), &listed));
    }

    log_debug!("qdl::detect", "Found {} EDL device(s)", devices.len());

    Ok(devices)
}

/// A USB device qdlrs may open, as its own selection logic sees it.
#[derive(Debug, Clone)]
pub(crate) struct EdlCandidate {
    pub path: String,
    pub product: Option<String>,
    pub obstacle: Option<EdlObstacle>,
}

/// Same filter as qdlrs `setup_usb_device`: Qualcomm VID with the EDL or ramdump PID.
fn edl_candidates() -> Result<Vec<EdlCandidate>, AppError> {
    Ok(usb_devices()?
        .filter(|dev| {
            dev.vendor_id() == QUALCOMM_VID
                && [EDL_PID, EDL_RAMDUMP_PID].contains(&dev.product_id())
        })
        .map(|dev| EdlCandidate {
            path: qdl_device_path(dev.bus_id(), dev.device_address()),
            product: dev.product_string().map(str::to_string),
            obstacle: obstacle(&dev),
        })
        .collect())
}

/// The serial qdlrs matches on: the whole tail after the first `_SN:` of the product string.
fn product_sn(product: &str) -> Option<&str> {
    product
        .find(PRODUCT_SN_MARKER)
        .map(|i| &product[i + PRODUCT_SN_MARKER.len()..])
}

pub(crate) fn board_not_found(path: &str) -> AppError {
    AppError::new(
        ErrorCode::QdlDeviceNotFound,
        format!("{path:?} is not a connected EDL device"),
    )
}

/// Serial that makes qdlrs open exactly the device at `path`; None only when it is the sole candidate.
pub(crate) fn select_edl_serial(
    path: &str,
    candidates: &[EdlCandidate],
) -> Result<Option<String>, AppError> {
    if !path.starts_with(QDL_PATH_PREFIX) {
        return Err(invalid_path_error(format!(
            "{path:?} is not an EDL device path"
        )));
    }

    let matches: Vec<&EdlCandidate> = candidates.iter().filter(|c| c.path == path).collect();
    let selected = match matches.as_slice() {
        [] => return Err(board_not_found(path)),
        [one] => *one,
        many => {
            return Err(AppError::new(
                ErrorCode::QdlMultipleDevices,
                format!("{path:?} matches {} EDL devices", many.len()),
            ))
        }
    };

    if let Some(obstacle) = selected.obstacle {
        return Err(obstacle.refusal(path));
    }

    let sn = selected
        .product
        .as_deref()
        .and_then(product_sn)
        .filter(|sn| !sn.is_empty());

    if candidates.len() == 1 {
        return Ok(sn.map(str::to_string));
    }

    let ambiguous = || {
        let found = candidates.len();
        AppError::new(
            ErrorCode::QdlMultipleDevices,
            format!("{found} EDL devices connected and {path:?} cannot be told apart by serial"),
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
pub(crate) fn resolve_edl_serial(path: &str) -> Result<Option<String>, AppError> {
    select_edl_serial(path, &edl_candidates()?)
}

#[cfg(test)]
#[path = "../../../tests/backend/qdl/detect.rs"]
mod tests;
