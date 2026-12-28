// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Fake block and EDL devices: only `devsim://` entries are added; real devices pass untouched or are hidden.

use crate::config::dev;
use crate::config::flash::SIMULATED_DEVICE_PREFIX;
use crate::devices::target::device_not_found_error;
use crate::devices::{BlockDevice, TAG_INVALID_PATH};
use crate::qdl::{QdlDevice, TAG_QDL_DEVICE_NOT_FOUND, TAG_QDL_DRIVER_MISSING};
use crate::utils::format_size;

use super::model::{validate_id, FakeDevice, FakeEdlDevice};
use super::state::View;

pub fn sim_path(id: &str) -> String {
    format!("{SIMULATED_DEVICE_PREFIX}{id}")
}

pub fn parse_sim_path(path: &str) -> Result<&str, String> {
    path.strip_prefix(SIMULATED_DEVICE_PREFIX)
        .ok_or_else(|| format!("{TAG_INVALID_PATH} {path:?} is not a simulated device path"))
        .and_then(|id| {
            validate_id(id)
                .map(|_| id)
                .map_err(|e| format!("{TAG_INVALID_PATH} {path:?}: {e}"))
        })
}

fn present(view: &View, id: &str, appear: Option<u64>, disappear: Option<u64>) -> bool {
    super::model::visible_at(appear, disappear, view.elapsed_ms) && !view.unplugged.contains(id)
}

fn to_block(device: &FakeDevice, size: u64) -> BlockDevice {
    BlockDevice {
        path: sim_path(&device.id),
        name: device.id.clone(),
        size,
        size_formatted: format_size(size),
        model: if device.model.is_empty() {
            dev::DEFAULT_MODEL.to_string()
        } else {
            device.model.clone()
        },
        is_removable: device.is_removable,
        is_system: device.is_system,
        bus_type: device.bus_type.clone(),
        is_read_only: device.is_read_only,
    }
}

pub fn find_block_device(
    view: &View,
    id: &str,
    vdisk_size: impl Fn(&str) -> Option<u64>,
) -> Option<(FakeDevice, BlockDevice)> {
    let device = view.scenario.devices.iter().find(|d| d.id == id)?;
    if !present(view, id, device.appear_after_ms, device.disappear_after_ms) {
        return None;
    }
    let size = if device.vdisk {
        vdisk_size(id)?
    } else {
        device.size_bytes
    };
    Some((device.clone(), to_block(device, size)))
}

pub fn list_block_devices(
    view: &View,
    real: impl FnOnce() -> Result<Vec<BlockDevice>, String>,
    vdisk_size: impl Fn(&str) -> Option<u64>,
) -> Result<Vec<BlockDevice>, String> {
    let mut devices = if view.scenario.hide_real_devices {
        Vec::new()
    } else {
        real()?
    };
    devices.extend(
        view.scenario
            .devices
            .iter()
            .filter_map(|d| find_block_device(view, &d.id, &vdisk_size).map(|(_, block)| block)),
    );
    Ok(devices)
}

/// A `devsim://` path never falls through to real I/O; a real one is refused while hidden.
pub fn route_block(
    view: &View,
    path: &str,
    vdisk_size: impl Fn(&str) -> Option<u64>,
) -> Result<Option<(FakeDevice, BlockDevice)>, String> {
    if crate::flash::is_simulated_path(path) {
        let id = parse_sim_path(path)?;
        return find_block_device(view, id, vdisk_size)
            .map(Some)
            .ok_or_else(|| device_not_found_error(path));
    }
    if view.scenario.hide_real_devices {
        return Err(format!(
            "{TAG_INVALID_PATH} {path:?}: real devices are hidden by the dev scenario"
        ));
    }
    Ok(None)
}

fn to_qdl(device: &FakeEdlDevice, address: u8) -> QdlDevice {
    QdlDevice {
        path: sim_path(&device.id),
        serial: device.serial.clone(),
        bus_id: dev::EDL_BUS_ID.to_string(),
        device_address: address,
        description: if device.description.is_empty() {
            dev::DEFAULT_EDL_DESCRIPTION.to_string()
        } else {
            device.description.clone()
        },
        needs_driver: device.needs_driver,
    }
}

pub fn real_edl_blocked(view: &View) -> bool {
    view.scenario.hide_real_devices || !view.scenario.edl_devices.is_empty()
}

pub fn find_edl_device(view: &View, id: &str) -> Option<QdlDevice> {
    let (index, device) = view
        .scenario
        .edl_devices
        .iter()
        .enumerate()
        .find(|(_, d)| d.id == id)?;
    present(view, id, device.appear_after_ms, device.disappear_after_ms)
        .then(|| to_qdl(device, u8::try_from(index + 1).unwrap_or(u8::MAX)))
}

pub fn route_edl(view: &View, path: &str) -> Result<Option<QdlDevice>, String> {
    if crate::flash::is_simulated_path(path) {
        let id = parse_sim_path(path)?;
        let device = find_edl_device(view, id).ok_or_else(|| {
            format!("{TAG_QDL_DEVICE_NOT_FOUND} {path:?} is not a connected EDL device")
        })?;
        if device.needs_driver {
            return Err(format!(
                "{TAG_QDL_DRIVER_MISSING} {path:?} has no WinUSB driver"
            ));
        }
        return Ok(Some(device));
    }
    if real_edl_blocked(view) {
        return Err(format!(
            "{TAG_INVALID_PATH} {path:?}: real EDL devices are hidden by the dev scenario"
        ));
    }
    Ok(None)
}

pub fn edl_override(view: &View) -> Option<Vec<QdlDevice>> {
    real_edl_blocked(view).then(|| {
        view.scenario
            .edl_devices
            .iter()
            .filter_map(|d| find_edl_device(view, &d.id))
            .collect()
    })
}

#[cfg(test)]
#[path = "../../../tests/backend/dev_scenarios/devices.rs"]
pub(crate) mod tests;
