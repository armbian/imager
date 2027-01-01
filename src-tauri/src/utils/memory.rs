// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! How much memory the computer has left at this moment.

/// Bytes a program can take now without the system having to swap; `None` when the system does not say.
#[cfg(target_os = "linux")]
pub fn available_memory() -> Option<u64> {
    mem_available(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

/// The kernel's own estimate, in kB: free memory plus the caches it can drop.
#[cfg(target_os = "linux")]
fn mem_available(meminfo: &str) -> Option<u64> {
    let line = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kilobytes.checked_mul(1024)
}

/// Bytes a program can take now without the system having to swap; `None` when the system does not say.
#[cfg(target_os = "macos")]
pub fn available_memory() -> Option<u64> {
    // libc marks its own as deprecated, for a crate of this one function.
    extern "C" {
        fn mach_host_self() -> libc::mach_port_t;
    }

    let mut count = libc::HOST_VM_INFO64_COUNT;
    let (status, vm, page_size) = unsafe {
        let mut vm: libc::vm_statistics64 = std::mem::zeroed();
        let status = libc::host_statistics64(
            mach_host_self(),
            libc::HOST_VM_INFO64,
            (&mut vm as *mut libc::vm_statistics64).cast(),
            &mut count,
        );
        (status, vm, libc::sysconf(libc::_SC_PAGESIZE))
    };
    if status != libc::KERN_SUCCESS {
        return None;
    }
    // Not the inactive pages: they also hold the data of other programs, to be compressed first.
    let pages = u64::from(vm.free_count)
        + u64::from(vm.external_page_count)
        + u64::from(vm.purgeable_count);
    pages.checked_mul(u64::try_from(page_size).ok()?)
}

/// Bytes a program can take now without the system having to swap; `None` when the system does not say.
#[cfg(windows)]
pub fn available_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let known = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    known.then_some(status.ullAvailPhys)
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/memory.rs"]
mod tests;
