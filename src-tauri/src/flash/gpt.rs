// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! GPT evidence and relocation for UEFI 2.11 §5.3. Native adapters are not qualified.

use crate::config::flash::{
    GPT_IMAGE_SECTOR_SIZE, GPT_MAX_ENTRY_ARRAY_BYTES, GPT_MIN_ENTRY_ARRAY_BYTES,
    GPT_RESERVED_ENTRY_ATTRIBUTE_MASK,
};
use std::collections::HashSet;

#[cfg(any(test, debug_assertions))]
pub(crate) const TAG_GPT_RELOCATE_FAILED: &str = "[GPT_RELOCATE_FAILED]";

const SECTOR: u64 = GPT_IMAGE_SECTOR_SIZE;
const SECTOR_LEN: usize = SECTOR as usize;
const PREFIX_LEN: usize = 2 * SECTOR_LEN;
const MIN_ARRAY_SECTORS: u64 = GPT_MIN_ENTRY_ARRAY_BYTES / SECTOR;
const MAX_TAIL_BYTES: u64 = GPT_MAX_ENTRY_ARRAY_BYTES + SECTOR;

const MBR_SIGNATURE: usize = 510;
const MBR_BOOT_SIGNATURE: [u8; 2] = [0x55, 0xAA];
const MBR_RECORDS: usize = 446;
const MBR_RECORD_LEN: usize = 16;
const MBR_RECORD_TYPE: usize = MBR_RECORDS + 4;
const MBR_RECORD_START: usize = MBR_RECORDS + 8;
const MBR_RECORD_SIZE: usize = MBR_RECORDS + 12;
const MBR_PROTECTIVE_TYPE: u8 = 0xEE;

const ISO9660_ID_OFFSET: u64 = 0x8001;
const ISO9660_ID: &[u8; 5] = b"CD001";

const GPT_SIGNATURE: &[u8; 8] = b"EFI PART";
const GPT_REVISION_1_0: u32 = 0x0001_0000;
const HDR_REVISION: usize = 8;
const HDR_SIZE: usize = 12;
const HDR_CRC: usize = 16;
const HDR_RESERVED: usize = 20;
const HDR_MY_LBA: usize = 24;
const HDR_ALT_LBA: usize = 32;
const HDR_FIRST_USABLE: usize = 40;
const HDR_LAST_USABLE: usize = 48;
const HDR_DISK_GUID: usize = 56;
const HDR_ENTRY_LBA: usize = 72;
const HDR_ENTRY_COUNT: usize = 80;
const HDR_ENTRY_SIZE: usize = 84;
const HDR_ENTRIES_CRC: usize = 88;
const HDR_V1_SIZE: usize = 92;

const GUID_LEN: usize = 16;
const ENTRY_MIN_SIZE: u32 = 128;
const ENTRY_FIRST_LBA: usize = 32;
const ENTRY_LAST_LBA: usize = 40;
const ENTRY_ATTRIBUTES: usize = 48;
const ESP_TYPE_GUID: [u8; GUID_LEN] = [
    0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DeviceGeometry {
    pub size: u64,
    pub sector_size: u64,
}

struct Header {
    my_lba: u64,
    alt_lba: u64,
    first_usable: u64,
    last_usable: u64,
    disk_guid: [u8; GUID_LEN],
    entry_lba: u64,
    entry_count: u32,
    entry_size: u32,
    entries_crc: u32,
}

fn le_u32(b: &[u8], at: usize) -> u32 {
    let mut a = [0; 4];
    a.copy_from_slice(&b[at..at + 4]);
    u32::from_le_bytes(a)
}

fn le_u64(b: &[u8], at: usize) -> u64 {
    let mut a = [0; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_u64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

fn header_crc(raw: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&raw[..HDR_CRC]);
    h.update(&[0; 4]);
    h.update(&raw[HDR_RESERVED..HDR_V1_SIZE]);
    h.finalize()
}

fn is_zero(bytes: &[u8]) -> bool {
    bytes.iter().all(|b| *b == 0)
}

fn parse_header(sector: &[u8]) -> Result<Header, &'static str> {
    if sector.len() != SECTOR_LEN || !sector.starts_with(GPT_SIGNATURE) {
        return Err("no complete EFI PART header");
    }
    if le_u32(sector, HDR_REVISION) != GPT_REVISION_1_0
        || le_u32(sector, HDR_SIZE) != HDR_V1_SIZE as u32
    {
        return Err("unsupported GPT revision or header size");
    }
    if !is_zero(&sector[HDR_RESERVED..HDR_MY_LBA]) || !is_zero(&sector[HDR_V1_SIZE..]) {
        return Err("nonzero reserved GPT header bytes");
    }
    if header_crc(sector) != le_u32(sector, HDR_CRC) {
        return Err("GPT header CRC mismatch");
    }
    let entry_size = le_u32(sector, HDR_ENTRY_SIZE);
    if entry_size < ENTRY_MIN_SIZE || !entry_size.is_power_of_two() {
        return Err("invalid GPT partition entry size");
    }
    let mut disk_guid = [0; GUID_LEN];
    disk_guid.copy_from_slice(&sector[HDR_DISK_GUID..HDR_DISK_GUID + GUID_LEN]);
    if is_zero(&disk_guid) {
        return Err("missing GPT disk GUID");
    }
    Ok(Header {
        my_lba: le_u64(sector, HDR_MY_LBA),
        alt_lba: le_u64(sector, HDR_ALT_LBA),
        first_usable: le_u64(sector, HDR_FIRST_USABLE),
        last_usable: le_u64(sector, HDR_LAST_USABLE),
        disk_guid,
        entry_lba: le_u64(sector, HDR_ENTRY_LBA),
        entry_count: le_u32(sector, HDR_ENTRY_COUNT),
        entry_size,
        entries_crc: le_u32(sector, HDR_ENTRIES_CRC),
    })
}

impl Header {
    fn array_bytes(&self) -> Result<u64, &'static str> {
        let bytes = u64::from(self.entry_count) * u64::from(self.entry_size);
        if bytes == 0 || bytes > GPT_MAX_ENTRY_ARRAY_BYTES {
            return Err("invalid GPT partition entry array length");
        }
        Ok(bytes)
    }

    fn reserved_sectors(&self) -> Result<u64, &'static str> {
        Ok(self.array_bytes()?.div_ceil(SECTOR).max(MIN_ARRAY_SECTORS))
    }
}

fn rebuilt(
    mut sector: [u8; SECTOR_LEN],
    my: u64,
    alt: u64,
    array: u64,
    last: u64,
) -> [u8; SECTOR_LEN] {
    put_u64(&mut sector, HDR_MY_LBA, my);
    put_u64(&mut sector, HDR_ALT_LBA, alt);
    put_u64(&mut sector, HDR_ENTRY_LBA, array);
    put_u64(&mut sector, HDR_LAST_USABLE, last);
    let crc = header_crc(&sector);
    put_u32(&mut sector, HDR_CRC, crc);
    sector
}

fn pmbr_span(sectors: u64) -> u32 {
    u32::try_from(sectors - 1).unwrap_or(u32::MAX)
}

fn is_pure_pmbr(lba0: &[u8], sectors: u64) -> bool {
    lba0[MBR_SIGNATURE..] == MBR_BOOT_SIGNATURE
        && lba0[MBR_RECORDS] == 0
        && lba0[MBR_RECORD_TYPE] == MBR_PROTECTIVE_TYPE
        && le_u32(lba0, MBR_RECORD_START) == 1
        && le_u32(lba0, MBR_RECORD_SIZE) == pmbr_span(sectors)
        && is_zero(&lba0[MBR_RECORDS + MBR_RECORD_LEN..MBR_SIGNATURE])
}

fn validate_pair(primary: &Header, backup: &Header, sectors: u64) -> Result<(), &'static str> {
    let reserved_sectors = primary.reserved_sectors()?;
    if primary.my_lba != 1
        || primary.alt_lba != sectors - 1
        || primary.entry_lba < 2
        || primary
            .entry_lba
            .checked_add(reserved_sectors)
            .is_none_or(|end| end > primary.first_usable)
        || primary.first_usable > primary.last_usable
    {
        return Err("invalid primary GPT geometry or undersized entry array reservation");
    }
    if backup.my_lba != sectors - 1
        || backup.alt_lba != 1
        || backup.first_usable != primary.first_usable
        || backup.last_usable != primary.last_usable
        || backup.disk_guid != primary.disk_guid
        || backup.entry_count != primary.entry_count
        || backup.entry_size != primary.entry_size
        || backup.entries_crc != primary.entries_crc
        || backup.entry_lba <= primary.last_usable
        || backup
            .entry_lba
            .checked_add(reserved_sectors)
            .is_none_or(|end| end > backup.my_lba)
    {
        return Err("invalid backup GPT geometry or undersized entry array reservation");
    }
    Ok(())
}

fn validate_array(header: &Header, entries: &[u8]) -> Result<(), &'static str> {
    if crc32fast::hash(entries) != header.entries_crc {
        return Err("GPT partition entry array CRC mismatch");
    }
    let mut guids = HashSet::new();
    let mut ranges = Vec::new();
    let mut has_esp = false;
    for entry in entries.chunks_exact(header.entry_size as usize) {
        if !is_zero(&entry[ENTRY_MIN_SIZE as usize..]) {
            return Err("nonzero reserved GPT partition entry bytes");
        }
        let partition_type = &entry[..GUID_LEN];
        if is_zero(partition_type) {
            continue;
        }
        if le_u64(entry, ENTRY_ATTRIBUTES) & GPT_RESERVED_ENTRY_ATTRIBUTE_MASK != 0 {
            return Err("nonzero reserved GPT partition attribute bits");
        }
        let guid = &entry[GUID_LEN..2 * GUID_LEN];
        let first = le_u64(entry, ENTRY_FIRST_LBA);
        let last = le_u64(entry, ENTRY_LAST_LBA);
        if is_zero(guid)
            || !guids.insert(guid)
            || first > last
            || first < header.first_usable
            || last > header.last_usable
        {
            return Err("invalid GPT partition identity or bounds");
        }
        ranges.push((first, last));
        has_esp |= partition_type == ESP_TYPE_GUID;
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 >= pair[1].0) {
        return Err("overlapping GPT partitions");
    }
    if !has_esp {
        return Err("no EFI System Partition");
    }
    Ok(())
}

struct Region {
    offset: u64,
    bytes: Vec<u8>,
}

impl Region {
    fn new(offset: u64, len: u64) -> Self {
        Self {
            offset,
            bytes: vec![0; len as usize],
        }
    }

    fn capture(&mut self, offset: u64, chunk: &[u8]) {
        copy_intersection(self.offset, &mut self.bytes, offset, chunk);
    }

    fn slice(&self, lba: u64, len: usize) -> Option<&[u8]> {
        let start = usize::try_from(lba.checked_mul(SECTOR)?.checked_sub(self.offset)?).ok()?;
        self.bytes.get(start..start.checked_add(len)?)
    }
}

fn copy_intersection(dst_offset: u64, dst: &mut [u8], src_offset: u64, src: &[u8]) {
    let from = dst_offset.max(src_offset);
    let to = (dst_offset + dst.len() as u64).min(src_offset + src.len() as u64);
    if from < to {
        let len = (to - from) as usize;
        let src = &src[(from - src_offset) as usize..][..len];
        dst[(from - dst_offset) as usize..][..len].copy_from_slice(src);
    }
}

pub(crate) struct Capture {
    geometry: DeviceGeometry,
    size: u64,
    prefix: [u8; PREFIX_LEN],
    iso: [u8; ISO9660_ID.len()],
    arrays: Option<(Region, Region)>,
}

impl Capture {
    pub(crate) fn new(size: u64, geometry: DeviceGeometry) -> Option<Self> {
        let sectors = size / SECTOR;
        if geometry.sector_size != SECTOR
            || !size.is_multiple_of(SECTOR)
            || !geometry.size.is_multiple_of(SECTOR)
            || geometry.size <= size
            || sectors < 3 + 2 * MIN_ARRAY_SECTORS + 1
        {
            return None;
        }
        Some(Self {
            geometry,
            size,
            prefix: [0; PREFIX_LEN],
            iso: [0; ISO9660_ID.len()],
            arrays: None,
        })
    }

    pub(crate) fn update(&mut self, offset: u64, chunk: &[u8]) {
        copy_intersection(0, &mut self.prefix, offset, chunk);
        copy_intersection(ISO9660_ID_OFFSET, &mut self.iso, offset, chunk);
        if offset < PREFIX_LEN as u64 && offset + chunk.len() as u64 >= PREFIX_LEN as u64 {
            self.arrays = self.locate_arrays();
        }
        if let Some((primary, tail)) = &mut self.arrays {
            primary.capture(offset, chunk);
            tail.capture(offset, chunk);
        }
    }

    fn locate_arrays(&self) -> Option<(Region, Region)> {
        let sectors = self.size / SECTOR;
        if !is_pure_pmbr(&self.prefix[..SECTOR_LEN], sectors) {
            return None;
        }
        let primary = parse_header(&self.prefix[SECTOR_LEN..]).ok()?;
        let array_bytes = primary.array_bytes().ok()?.next_multiple_of(SECTOR);
        let reserved_sectors = primary.reserved_sectors().ok()?;
        if primary.my_lba != 1
            || primary.alt_lba != sectors - 1
            || primary.entry_lba < 2
            || primary.entry_lba.checked_add(reserved_sectors)? > primary.first_usable
            || primary.first_usable > primary.last_usable
            || primary.last_usable.checked_add(1 + reserved_sectors)? > sectors - 1
        {
            return None;
        }
        let tail_offset =
            ((primary.last_usable + 1) * SECTOR).max(self.size.saturating_sub(MAX_TAIL_BYTES));
        Some((
            Region::new(primary.entry_lba * SECTOR, array_bytes),
            Region::new(tail_offset, self.size - tail_offset),
        ))
    }

    pub(crate) fn plan(self) -> Result<Plan, &'static str> {
        if &self.iso == ISO9660_ID {
            return Err("ISO9660 hybrid image");
        }
        let m = self.size / SECTOR;
        let n = self.geometry.size / SECTOR;
        let (array, tail) = self
            .arrays
            .ok_or("no eligible primary GPT and protective MBR")?;
        let primary_bytes: [u8; SECTOR_LEN] = self.prefix[SECTOR_LEN..]
            .try_into()
            .map_err(|_| "missing primary GPT")?;
        let backup_bytes = tail.slice(m - 1, SECTOR_LEN).ok_or("missing backup GPT")?;
        let primary = parse_header(&primary_bytes)?;
        let backup = parse_header(backup_bytes)?;
        validate_pair(&primary, &backup, m)?;
        let array_bytes = primary.array_bytes()? as usize;
        let original_backup_array = tail
            .slice(backup.entry_lba, array.bytes.len())
            .ok_or("backup GPT array outside captured metadata")?;
        if original_backup_array[..array_bytes] != array.bytes[..array_bytes] {
            return Err("backup GPT partition entries differ from primary");
        }
        validate_array(&primary, &array.bytes[..array_bytes])?;

        let reserve = primary.reserved_sectors()?;
        let new_array_lba = n
            .checked_sub(1 + reserve)
            .filter(|lba| *lba >= m)
            .ok_or("no room for a new backup GPT past the image")?;
        let new_primary = rebuilt(
            primary_bytes,
            1,
            n - 1,
            primary.entry_lba,
            new_array_lba - 1,
        );
        let new_backup = rebuilt(primary_bytes, n - 1, 1, new_array_lba, new_array_lba - 1);
        validate_pair(&parse_header(&new_primary)?, &parse_header(&new_backup)?, n)?;

        #[cfg(test)]
        {
            let pmbr: [u8; SECTOR_LEN] = self.prefix[..SECTOR_LEN]
                .try_into()
                .map_err(|_| "missing PMBR")?;
            let mut new_pmbr = pmbr;
            put_u32(&mut new_pmbr, MBR_RECORD_SIZE, pmbr_span(n));
            let old_backup: [u8; SECTOR_LEN] =
                backup_bytes.try_into().map_err(|_| "missing backup GPT")?;
            let mut retired_backup = old_backup;
            retired_backup[..GPT_SIGNATURE.len()].fill(0);
            let mut new_tail = vec![0; ((reserve + 1) * SECTOR) as usize];
            new_tail[..array.bytes.len()].copy_from_slice(&array.bytes);
            new_tail[(reserve * SECTOR) as usize..].copy_from_slice(&new_backup);
            Ok(Plan {
                geometry: self.geometry,
                array,
                original_backup_array: Region {
                    offset: backup.entry_lba * SECTOR,
                    bytes: original_backup_array.to_vec(),
                },
                new_tail,
                tail_offset: new_array_lba * SECTOR,
                edits: [
                    Edit {
                        offset: 0,
                        before: pmbr,
                        after: new_pmbr,
                    },
                    Edit {
                        offset: SECTOR,
                        before: primary_bytes,
                        after: new_primary,
                    },
                    Edit {
                        offset: (m - 1) * SECTOR,
                        before: old_backup,
                        after: retired_backup,
                    },
                ],
            })
        }
        #[cfg(not(test))]
        Ok(Plan {})
    }
}

#[cfg(test)]
struct Edit {
    offset: u64,
    before: [u8; SECTOR_LEN],
    after: [u8; SECTOR_LEN],
}

pub(crate) struct Plan {
    #[cfg(test)]
    geometry: DeviceGeometry,
    #[cfg(test)]
    array: Region,
    #[cfg(test)]
    original_backup_array: Region,
    #[cfg(test)]
    new_tail: Vec<u8>,
    #[cfg(test)]
    tail_offset: u64,
    #[cfg(test)]
    edits: [Edit; 3],
}

#[cfg(test)]
mod transaction;
#[cfg(all(test, debug_assertions, target_os = "macos"))]
pub(crate) use transaction::test_support;
