// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! DiskArbitration bindings and typed reads of a disk description.

use core_foundation::base::{kCFAllocatorDefault, CFType};
use core_foundation::base::{CFAllocatorRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::c_void;
use std::os::raw::c_char;

pub enum DASession {}
pub type DASessionRef = *mut DASession;

pub enum DADisk {}
pub type DADiskRef = *mut DADisk;

pub type DADiskAppearedCallback = extern "C" fn(disk: DADiskRef, context: *mut c_void);

#[link(name = "DiskArbitration", kind = "framework")]
extern "C" {
    pub fn DASessionCreate(allocator: CFAllocatorRef) -> DASessionRef;
    pub fn DASessionScheduleWithRunLoop(
        session: DASessionRef,
        runLoop: core_foundation::runloop::CFRunLoopRef,
        mode: CFStringRef,
    );
    pub fn DASessionUnscheduleFromRunLoop(
        session: DASessionRef,
        runLoop: core_foundation::runloop::CFRunLoopRef,
        mode: CFStringRef,
    );
    pub fn DARegisterDiskAppearedCallback(
        session: DASessionRef,
        match_dict: CFDictionaryRef,
        callback: DADiskAppearedCallback,
        context: *mut c_void,
    );
    pub fn DADiskCopyDescription(disk: DADiskRef) -> CFDictionaryRef;
    pub fn DADiskGetBSDName(disk: DADiskRef) -> *const c_char;
}

#[link(name = "DiskArbitration", kind = "framework")]
extern "C" {
    pub static kDADiskDescriptionMediaSizeKey: CFStringRef;
    pub static kDADiskDescriptionDeviceProtocolKey: CFStringRef;
    pub static kDADiskDescriptionDeviceInternalKey: CFStringRef;
    pub static kDADiskDescriptionMediaRemovableKey: CFStringRef;
    pub static kDADiskDescriptionMediaWritableKey: CFStringRef;
    pub static kDADiskDescriptionMediaNameKey: CFStringRef;
    pub static kDADiskDescriptionMediaWholeKey: CFStringRef;
    pub static kDADiskDescriptionMediaIconKey: CFStringRef;
    pub static kDADiskDescriptionDeviceModelKey: CFStringRef;
    pub static kDADiskDescriptionMediaContentKey: CFStringRef;
}

pub struct SafeSession(pub DASessionRef);

impl Drop for SafeSession {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                core_foundation::base::CFRelease(self.0 as core_foundation::base::CFTypeRef);
            }
        }
    }
}

impl SafeSession {
    pub fn new() -> Option<Self> {
        unsafe {
            let session = DASessionCreate(kCFAllocatorDefault);
            if session.is_null() {
                None
            } else {
                Some(SafeSession(session))
            }
        }
    }
}

pub fn get_string(dict: &CFDictionary<CFString, CFType>, key: CFStringRef) -> Option<String> {
    unsafe {
        let cf_key = CFString::wrap_under_get_rule(key);
        dict.find(cf_key)
            .and_then(|val| val.downcast::<CFString>())
            .map(|s| s.to_string())
    }
}

pub fn get_bool(dict: &CFDictionary<CFString, CFType>, key: CFStringRef) -> Option<bool> {
    unsafe {
        let cf_key = CFString::wrap_under_get_rule(key);
        dict.find(cf_key)
            .and_then(|val| val.downcast::<CFBoolean>())
            .map(|b| b == CFBoolean::true_value())
    }
}

pub fn get_u64(dict: &CFDictionary<CFString, CFType>, key: CFStringRef) -> Option<u64> {
    unsafe {
        let cf_key = CFString::wrap_under_get_rule(key);
        dict.find(cf_key)
            .and_then(|val| val.downcast::<CFNumber>())
            .and_then(|n| n.to_i64())
            .map(|n| n as u64)
    }
}
