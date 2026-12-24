// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) const LINUX_FS_GUID: [u8; GUID_LEN] = [
    0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4,
];
pub(crate) const ESP_GUID: [u8; GUID_LEN] = ESP_TYPE_GUID;
pub(crate) const BOOT_CODE: u8 = 0xEB;

pub(crate) struct Layout {
    pub sectors: u64,
    pub entry_lba: u64,
    pub entry_count: u32,
    pub entry_size: u32,
    pub first_usable: u64,
    pub partitions: Vec<([u8; GUID_LEN], u64, u64)>,
}

impl Layout {
    /// ESP with patterned data and a zero-filled root, like an sfdisk-built Armbian image.
    pub(crate) fn uefi(sectors: u64) -> Self {
        let last_usable = sectors - 2 - 32;
        Layout {
            sectors,
            entry_lba: 2,
            entry_count: 128,
            entry_size: 128,
            first_usable: 2048,
            partitions: vec![(ESP_GUID, 2048, 6143), (LINUX_FS_GUID, 6144, last_usable)],
        }
    }

    pub(crate) fn entry_sectors(&self) -> u64 {
        (u64::from(self.entry_count) * u64::from(self.entry_size)).div_ceil(SECTOR)
    }

    pub(crate) fn last_usable(&self) -> u64 {
        self.sectors - 2 - self.entry_sectors()
    }
}

pub(crate) fn header(layout: &Layout, my: u64, alt: u64, entry_lba: u64, crc: u32) -> Vec<u8> {
    let mut h = vec![0u8; SECTOR_LEN];
    h[..8].copy_from_slice(GPT_SIGNATURE);
    h[8..12].copy_from_slice(&[0, 0, 1, 0]);
    put_u32(&mut h, HDR_SIZE, HDR_V1_SIZE as u32);
    put_u64(&mut h, HDR_MY_LBA, my);
    put_u64(&mut h, HDR_ALT_LBA, alt);
    put_u64(&mut h, HDR_FIRST_USABLE, layout.first_usable);
    put_u64(&mut h, HDR_LAST_USABLE, layout.last_usable());
    h[HDR_DISK_GUID..HDR_DISK_GUID + GUID_LEN].copy_from_slice(&[0x5A; GUID_LEN]);
    put_u64(&mut h, HDR_ENTRY_LBA, entry_lba);
    put_u32(&mut h, HDR_ENTRY_COUNT, layout.entry_count);
    put_u32(&mut h, HDR_ENTRY_SIZE, layout.entry_size);
    put_u32(&mut h, HDR_ENTRIES_CRC, crc);
    reseal(&mut h);
    h
}

/// Recompute the header CRC after a test edit.
pub(crate) fn reseal(h: &mut [u8]) {
    let crc = header_crc(h);
    put_u32(h, HDR_CRC, crc);
}

pub(crate) fn build_image(layout: &Layout) -> Vec<u8> {
    let m = layout.sectors;
    let mut img = vec![0u8; (m * SECTOR) as usize];
    if let Some((_, first, last)) = layout.partitions.iter().find(|p| p.0 == ESP_GUID) {
        for lba in *first..=*last {
            let at = (lba * SECTOR) as usize;
            for (i, b) in img[at..at + SECTOR_LEN].iter_mut().enumerate() {
                *b = ((lba as usize * 31 + i) % 251) as u8 + 1;
            }
        }
    }

    img[..440].fill(BOOT_CODE);
    let rec = MBR_RECORDS;
    img[rec + 1..rec + 4].copy_from_slice(&[0x00, 0x02, 0x00]);
    img[MBR_RECORD_TYPE] = MBR_PROTECTIVE_TYPE;
    img[rec + 5..rec + 8].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
    put_u32(&mut img, MBR_RECORD_START, 1);
    put_u32(
        &mut img,
        MBR_RECORD_SIZE,
        u32::try_from(m - 1).unwrap_or(u32::MAX),
    );
    img[MBR_SIGNATURE..MBR_SIGNATURE + 2].copy_from_slice(&MBR_BOOT_SIGNATURE);

    let e = layout.entry_sectors();
    let array_bytes = (u64::from(layout.entry_count) * u64::from(layout.entry_size)) as usize;
    let mut array = vec![0u8; (e * SECTOR) as usize];
    for (i, (guid, first, last)) in layout.partitions.iter().enumerate() {
        let at = i * layout.entry_size as usize;
        array[at..at + GUID_LEN].copy_from_slice(guid);
        array[at + GUID_LEN..at + 2 * GUID_LEN].copy_from_slice(&[i as u8 + 0x10; GUID_LEN]);
        put_u64(&mut array, at + ENTRY_FIRST_LBA, *first);
        put_u64(&mut array, at + ENTRY_LAST_LBA, *last);
        array[at + 56] = b'p';
    }
    let crc = crc32fast::hash(&array[..array_bytes]);

    let put = |img: &mut Vec<u8>, lba: u64, data: &[u8]| {
        let at = (lba * SECTOR) as usize;
        img[at..at + data.len()].copy_from_slice(data);
    };
    put(
        &mut img,
        1,
        &header(layout, 1, m - 1, layout.entry_lba, crc),
    );
    put(&mut img, layout.entry_lba, &array);
    put(&mut img, m - 1 - e, &array);
    put(&mut img, m - 1, &header(layout, m - 1, 1, m - 1 - e, crc));
    img
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Event {
    Write(u64, u64),
    Flush,
}

pub(super) struct MemDisk {
    pub(super) sectors: BTreeMap<u64, Vec<u8>>,
    pub(super) stamp: MediaStamp,
    pub(super) wrap: Option<u64>,
    pub(super) events: Vec<Event>,
    pub(super) partial_write: Option<usize>,
    pub(super) fail_flush: Option<usize>,
    pub(super) fail_read: Option<(u64, usize)>,
    pub(super) corrupt_read: Option<(u64, usize)>,
    pub(super) change_media_at: Option<usize>,
    pub(super) modify_at: Option<(usize, u64)>,
    pub(super) cancel_at: Option<(usize, Arc<FlashState>)>,
    pub(super) writes: usize,
    checks: usize,
    flushes: usize,
}

impl MemDisk {
    pub(super) fn with_image(image: &[u8], device_sectors: u64) -> Self {
        let mut disk = Self {
            sectors: BTreeMap::new(),
            stamp: MediaStamp {
                geometry: DeviceGeometry {
                    size: device_sectors * SECTOR,
                    sector_size: SECTOR,
                },
                incarnation: 1,
            },
            wrap: None,
            events: Vec::new(),
            partial_write: None,
            fail_flush: None,
            fail_read: None,
            corrupt_read: None,
            change_media_at: None,
            modify_at: None,
            cancel_at: None,
            writes: 0,
            checks: 0,
            flushes: 0,
        };
        disk.load_image(image);
        disk
    }

    pub(super) fn load_image(&mut self, image: &[u8]) {
        for (lba, chunk) in image.chunks(SECTOR_LEN).enumerate() {
            if is_zero(chunk) {
                self.sectors.remove(&(lba as u64));
            } else {
                let mut sector = vec![0; SECTOR_LEN];
                sector[..chunk.len()].copy_from_slice(chunk);
                self.sectors.insert(lba as u64, sector);
            }
        }
    }

    fn physical(&self, lba: u64) -> u64 {
        self.wrap.map_or(lba, |wrap| lba % wrap)
    }

    pub(super) fn sector(&self, lba: u64) -> [u8; SECTOR_LEN] {
        let mut sector = [0; SECTOR_LEN];
        if let Some(physical) = self.sectors.get(&self.physical(lba)) {
            sector.copy_from_slice(physical);
        }
        sector
    }

    pub(super) fn to_vec(&self) -> Vec<u8> {
        let mut bytes = vec![0; self.stamp.geometry.size as usize];
        for (lba, buf) in bytes.as_chunks_mut::<SECTOR_LEN>().0.iter_mut().enumerate() {
            buf.copy_from_slice(&self.sector(lba as u64));
        }
        bytes
    }

    fn check(&self, offset: u64, len: usize) -> io::Result<()> {
        if !offset.is_multiple_of(SECTOR)
            || !len.is_multiple_of(SECTOR_LEN)
            || offset
                .checked_add(len as u64)
                .is_none_or(|end| end > self.stamp.geometry.size)
        {
            return Err(io::Error::other("out-of-range or unaligned I/O"));
        }
        Ok(())
    }
}

impl SectorDevice for MemDisk {
    fn confirm_media(&mut self, stamp: MediaStamp) -> io::Result<()> {
        let call = self.checks;
        self.checks += 1;
        if self.change_media_at == Some(call) {
            self.stamp.incarnation += 1;
        }
        if let Some((_, lba)) = self.modify_at.filter(|(at, _)| *at == call) {
            let mut sector = self.sector(lba);
            sector[0] ^= 0xFF;
            self.sectors.insert(self.physical(lba), sector.to_vec());
        }
        if let Some((_, state)) = self.cancel_at.as_ref().filter(|(at, _)| *at == call) {
            state.request_cancel();
        }
        if self.stamp != stamp {
            return Err(io::Error::other("media changed"));
        }
        Ok(())
    }

    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.check(offset, buf.len())?;
        for (index, chunk) in buf.as_chunks_mut::<SECTOR_LEN>().0.iter_mut().enumerate() {
            let lba = offset / SECTOR + index as u64;
            if self
                .fail_read
                .is_some_and(|(at, after)| at == lba && self.writes >= after)
            {
                return Err(io::Error::other("injected read failure"));
            }
            chunk.copy_from_slice(&self.sector(lba));
            if self
                .corrupt_read
                .is_some_and(|(at, after)| at == lba && self.writes >= after)
            {
                chunk[0] ^= 0xFF;
            }
        }
        Ok(())
    }

    fn write_all_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()> {
        self.check(offset, buf.len())?;
        self.events.push(Event::Write(
            offset / SECTOR,
            (buf.len() / SECTOR_LEN) as u64,
        ));
        let partial = self.partial_write == Some(self.writes);
        self.writes += 1;
        for (index, chunk) in buf.as_chunks::<SECTOR_LEN>().0.iter().enumerate() {
            let lba = self.physical(offset / SECTOR + index as u64);
            if partial {
                let mut sector = self.sector(offset / SECTOR + index as u64);
                sector[..SECTOR_LEN / 2].copy_from_slice(&chunk[..SECTOR_LEN / 2]);
                self.sectors.insert(lba, sector.to_vec());
                return Err(io::Error::other("injected partial write"));
            }
            self.sectors.insert(lba, chunk.to_vec());
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.events.push(Event::Flush);
        let fail = self.fail_flush == Some(self.flushes);
        self.flushes += 1;
        if fail {
            return Err(io::Error::other("injected flush failure"));
        }
        Ok(())
    }
}
