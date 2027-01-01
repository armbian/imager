// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Tells an eMMC from an SD card: Windows puts both on the SD bus.

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_Locate_DevNodeW,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CONFIGRET, CR_BUFFER_SMALL,
    CR_SUCCESS, CR_WRONG_TYPE,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_InstanceId, DEVPROPTYPE, DEVPROP_TYPE_STRING,
    DEVPROP_TYPE_STRING_LIST,
};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Ioctl::GUID_DEVINTERFACE_DISK;

use super::disk::{disk_number_of, try_open_with_access};
use crate::devices::types::emmc_from_compatible_ids;

/// The list can grow between the size call and the read.
const INTERFACE_LIST_ATTEMPTS: usize = 3;

/// Whether the disk is an eMMC, from the class of the card that carries it, or why it is unknown.
pub(super) fn is_emmc(disk_number: u32) -> Result<bool, String> {
    let interface = disk_interfaces()
        .map_err(|code| format!("disk list error {code}"))?
        .split(|&c| c == 0)
        .filter(|path| !path.is_empty())
        .map(|path| [path, &[0]].concat())
        .find(|path| interface_disk_number(path) == Some(disk_number))
        .ok_or("disk not listed")?;

    let instance = read_property(DEVPROP_TYPE_STRING, |kind, buffer, size| unsafe {
        CM_Get_Device_Interface_PropertyW(
            interface.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            kind,
            buffer,
            size,
            0,
        )
    })
    .map_err(|code| format!("instance error {code}"))?;

    let mut disk = 0u32;
    let mut card = 0u32;
    let located =
        unsafe { CM_Locate_DevNodeW(&mut disk, instance.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    if located != CR_SUCCESS {
        return Err(format!("device error {located}"));
    }
    let parent = unsafe { CM_Get_Parent(&mut card, disk, 0) };
    if parent != CR_SUCCESS {
        return Err(format!("parent error {parent}"));
    }

    let ids = read_property(DEVPROP_TYPE_STRING_LIST, |kind, buffer, size| unsafe {
        CM_Get_DevNode_PropertyW(card, &DEVPKEY_Device_CompatibleIds, kind, buffer, size, 0)
    })
    .map_err(|code| format!("class error {code}"))?;

    emmc_from_compatible_ids(&ids).ok_or_else(|| {
        let names = String::from_utf16_lossy(&ids).replace('\0', " ");
        format!("no SD class in {:?}", names.trim())
    })
}

/// NUL-separated paths of every disk present.
fn disk_interfaces() -> Result<Vec<u16>, CONFIGRET> {
    for _ in 0..INTERFACE_LIST_ATTEMPTS {
        let mut len = 0u32;
        let sized = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut len,
                &GUID_DEVINTERFACE_DISK,
                std::ptr::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if sized != CR_SUCCESS {
            return Err(sized);
        }
        let mut list = vec![0u16; len as usize];
        let read = unsafe {
            CM_Get_Device_Interface_ListW(
                &GUID_DEVINTERFACE_DISK,
                std::ptr::null(),
                list.as_mut_ptr(),
                len,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        match read {
            CR_SUCCESS => return Ok(list),
            CR_BUFFER_SMALL => continue,
            code => return Err(code),
        }
    }
    Err(CR_BUFFER_SMALL)
}

fn interface_disk_number(path: &[u16]) -> Option<u32> {
    let handle = try_open_with_access(path, 0).ok()?;
    let number = disk_number_of(handle);
    unsafe { CloseHandle(handle) };
    number
}

/// Reads a text property as NUL-terminated UTF-16, asking for its size first.
fn read_property(
    expected: DEVPROPTYPE,
    get: impl Fn(*mut DEVPROPTYPE, *mut u8, *mut u32) -> CONFIGRET,
) -> Result<Vec<u16>, CONFIGRET> {
    let mut kind: DEVPROPTYPE = 0;
    let mut size = 0u32;
    match get(&mut kind, std::ptr::null_mut(), &mut size) {
        CR_BUFFER_SMALL if kind == expected => {}
        CR_BUFFER_SMALL | CR_SUCCESS => return Err(CR_WRONG_TYPE),
        code => return Err(code),
    }

    // One spare element keeps the text terminated whatever Windows returns.
    let mut text = vec![0u16; (size as usize).div_ceil(size_of::<u16>()) + 1];
    match get(&mut kind, text.as_mut_ptr().cast(), &mut size) {
        CR_SUCCESS if kind == expected => Ok(text),
        CR_SUCCESS => Err(CR_WRONG_TYPE),
        code => Err(code),
    }
}
