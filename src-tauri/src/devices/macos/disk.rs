// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! What DiskArbitration says about one disk.

use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;

use super::bindings as da;
use crate::devices::types::{detect_sd_from_name, normalize_bus_type, BlockDevice};
use crate::utils::format_size;

/// None for partitions, APFS containers, virtual disks, and zero-size media.
pub(super) unsafe fn process_disk(disk: da::DADiskRef) -> Option<BlockDevice> {
    let desc_ref = da::DADiskCopyDescription(disk);
    if desc_ref.is_null() {
        return None;
    }
    let desc: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(desc_ref);

    // Whole-media only: skip partition slices.
    if !da::get_bool(&desc, da::kDADiskDescriptionMediaWholeKey).unwrap_or(false) {
        return None;
    }

    let bsd_name_ptr = da::DADiskGetBSDName(disk);
    if bsd_name_ptr.is_null() {
        return None;
    }
    let bsd_name = std::ffi::CStr::from_ptr(bsd_name_ptr)
        .to_string_lossy()
        .to_string();

    let size = da::get_u64(&desc, da::kDADiskDescriptionMediaSizeKey).unwrap_or(0);
    if size == 0 {
        return None;
    }

    let protocol =
        da::get_string(&desc, da::kDADiskDescriptionDeviceProtocolKey).unwrap_or_default();
    let content = da::get_string(&desc, da::kDADiskDescriptionMediaContentKey).unwrap_or_default();

    // Physical disks have a partition_scheme content or empty; APFS/synthesized disks carry a GUID.
    if !content.is_empty() && !content.contains("partition_scheme") {
        return None;
    }

    let proto_upper = protocol.to_uppercase();
    if proto_upper.contains("VIRTUAL") || proto_upper.contains("DISK IMAGE") {
        return None;
    }

    let is_internal = da::get_bool(&desc, da::kDADiskDescriptionDeviceInternalKey).unwrap_or(false);
    let is_removable =
        da::get_bool(&desc, da::kDADiskDescriptionMediaRemovableKey).unwrap_or(false);
    let is_writable = da::get_bool(&desc, da::kDADiskDescriptionMediaWritableKey).unwrap_or(true);
    let media_name = da::get_string(&desc, da::kDADiskDescriptionMediaNameKey).unwrap_or_default();
    let model = da::get_string(&desc, da::kDADiskDescriptionDeviceModelKey).unwrap_or_default();

    // Bus type from protocol, falling back to media name then icon resource.
    let bus_type = normalize_bus_type(&protocol)
        .or_else(|| detect_sd_from_name(&media_name))
        .or_else(|| check_sd_icon(&desc));

    let display_model = if !model.is_empty() {
        model.trim().to_string()
    } else {
        media_name
    };

    Some(BlockDevice {
        path: format!("/dev/{}", bsd_name),
        name: bsd_name,
        size,
        size_formatted: format_size(size),
        model: display_model,
        is_removable,
        is_system: is_internal && !is_removable,
        bus_type,
        is_read_only: !is_writable,
    })
}

/// Last resort for a reader whose protocol and name don't say SD: the icon file of its media.
unsafe fn check_sd_icon(desc: &CFDictionary<CFString, CFType>) -> Option<String> {
    use core_foundation_sys::dictionary::CFDictionaryGetValue;
    use core_foundation_sys::string::CFStringRef;

    let icon_key = CFString::wrap_under_get_rule(da::kDADiskDescriptionMediaIconKey);
    let icon_val = desc.find(icon_key)?;

    let icon_dict_ref = icon_val.as_CFTypeRef() as core_foundation_sys::dictionary::CFDictionaryRef;
    let resource_key = CFString::new("IOBundleResourceFile");
    let resource_ptr = CFDictionaryGetValue(icon_dict_ref, resource_key.as_concrete_TypeRef() as _);
    if resource_ptr.is_null() {
        return None;
    }

    let resource = CFString::wrap_under_get_rule(resource_ptr as CFStringRef);
    if resource.to_string().contains("SD") {
        Some("SD".to_string())
    } else {
        None
    }
}
