// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Dormant until a native adapter proves exclusion, media continuity, direct reads and durable flushes.

use super::*;
use crate::config;
use crate::flash::verify::{
    read_failed_err, verify_cancelled_err, verify_with, WrittenImage, TAG_VERIFY_MISMATCH,
};
use crate::flash::FlashState;
use crate::utils::tagged;
use sha2::{Digest, Sha256};
use std::io;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq, Eq)]
struct MediaStamp {
    geometry: DeviceGeometry,
    incarnation: u64,
}

trait SectorDevice {
    fn confirm_media(&mut self, stamp: MediaStamp) -> io::Result<()>;
    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
    fn write_all_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()>;
    fn flush(&mut self) -> io::Result<()>;
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    NotNeeded,
    Relocated,
}

fn verify_and_relocate(
    device: &mut impl SectorDevice,
    image: Option<WrittenImage>,
    stamp: MediaStamp,
    state: &FlashState,
) -> Result<Outcome, String> {
    let Some(image) = image else {
        return Ok(Outcome::NotNeeded);
    };
    let sector = usize::try_from(stamp.geometry.sector_size)
        .ok()
        .filter(|s| s.is_power_of_two() && config::flash::CHUNK_SIZE.is_multiple_of(*s))
        .ok_or_else(|| read_failed_err(0, "unusable sector size for read-back"))?;
    device
        .confirm_media(stamp)
        .map_err(|e| read_failed_err(0, e))?;
    let mut buffer = vec![0; config::flash::CHUNK_SIZE];
    let (size, digest, plan) = verify_with(image, state, &mut buffer, sector, |offset, buf| {
        device.read_exact_at(offset, buf)
    })?
    .into_relocation();
    device
        .confirm_media(stamp)
        .map_err(|e| read_failed_err(0, e))?;
    let Some(plan) = plan else {
        return Ok(Outcome::NotNeeded);
    };
    if plan.geometry != stamp.geometry {
        return Err(read_failed_err(
            0,
            "planned geometry differs from the verified handle",
        ));
    }

    for (offset, expected) in plan.original_regions() {
        let actual =
            read_region(device, offset, expected.len()).map_err(|e| read_failed_err(offset, e))?;
        if actual != expected {
            return Err(tagged(
                TAG_VERIFY_MISMATCH,
                format!("original GPT metadata changed at byte {offset}"),
            ));
        }
    }
    device
        .confirm_media(stamp)
        .map_err(|e| read_failed_err(0, e))?;
    let total = size
        .checked_mul(2)
        .ok_or_else(|| read_failed_err(0, "relocation verification length overflow"))?;
    state
        .enter_finalizing(total)
        .map_err(|_| verify_cancelled_err())?;

    relocate(device, stamp, &plan, &mut buffer, size, digest, state)
        .map_err(|e| tagged(TAG_GPT_RELOCATE_FAILED, e))?;
    state.finalizing_bytes.store(total, Ordering::SeqCst);
    Ok(Outcome::Relocated)
}

impl Plan {
    fn original_regions(&self) -> [(u64, &[u8]); 5] {
        [
            (self.edits[0].offset, &self.edits[0].before),
            (self.edits[1].offset, &self.edits[1].before),
            (self.array.offset, &self.array.bytes),
            (
                self.original_backup_array.offset,
                &self.original_backup_array.bytes,
            ),
            (self.edits[2].offset, &self.edits[2].before),
        ]
    }
}

fn read_region(device: &mut impl SectorDevice, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; len];
    device.read_exact_at(offset, &mut buf)?;
    Ok(buf)
}

fn write_region(
    device: &mut impl SectorDevice,
    size: u64,
    offset: u64,
    buf: &[u8],
) -> io::Result<()> {
    if buf.is_empty()
        || !buf.len().is_multiple_of(SECTOR_LEN)
        || !offset.is_multiple_of(SECTOR)
        || offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > size)
    {
        return Err(io::Error::other(
            "GPT write outside validated device geometry",
        ));
    }
    device.write_all_at(offset, buf)
}

fn relocate(
    device: &mut impl SectorDevice,
    stamp: MediaStamp,
    plan: &Plan,
    buffer: &mut [u8],
    size: u64,
    digest: [u8; 32],
    state: &FlashState,
) -> Result<(), String> {
    let device_size = stamp.geometry.size;
    write_region(device, device_size, plan.tail_offset, &plan.new_tail)
        .and_then(|_| device.flush())
        .map_err(|e| format!("writing or flushing the backup GPT: {e}"))?;
    device
        .confirm_media(stamp)
        .map_err(|e| format!("lost media after the backup write: {e}"))?;
    read_tail(device, plan)?;
    scan_image(device, buffer, size, digest, None, state)?;
    device
        .confirm_media(stamp)
        .map_err(|e| format!("lost media before the primary write: {e}"))?;

    for edit in [&plan.edits[1], &plan.edits[0]] {
        apply_edit(device, device_size, edit)?;
    }
    device
        .flush()
        .map_err(|e| format!("flushing the primary GPT and protective MBR: {e}"))?;
    device
        .confirm_media(stamp)
        .map_err(|e| format!("lost media after updating the primary GPT: {e}"))?;
    for edit in [&plan.edits[1], &plan.edits[0]] {
        if read_region(device, edit.offset, SECTOR_LEN)
            .map_err(|e| format!("reading GPT sector at byte {}: {e}", edit.offset))?
            != edit.after
        {
            return Err(format!(
                "GPT sector at byte {} read-back differs from the plan",
                edit.offset
            ));
        }
    }
    read_tail(device, plan)?;

    apply_edit(device, device_size, &plan.edits[2])?;
    device
        .flush()
        .map_err(|e| format!("flushing the retired backup signature: {e}"))?;
    device
        .confirm_media(stamp)
        .map_err(|e| format!("lost media after retiring the old GPT backup: {e}"))?;
    scan_image(device, buffer, size, digest, Some(&plan.edits), state)?;
    verify_final_pair(device, plan, stamp.geometry.size / SECTOR)?;
    device
        .confirm_media(stamp)
        .map_err(|e| format!("lost media before final verification completed: {e}"))
}

fn apply_edit(device: &mut impl SectorDevice, size: u64, edit: &Edit) -> Result<(), String> {
    if edit.before != edit.after {
        write_region(device, size, edit.offset, &edit.after)
            .map_err(|e| format!("writing GPT sector at byte {}: {e}", edit.offset))?;
    }
    Ok(())
}

fn read_tail(device: &mut impl SectorDevice, plan: &Plan) -> Result<Vec<u8>, String> {
    let tail = read_region(device, plan.tail_offset, plan.new_tail.len())
        .map_err(|e| format!("reading back the backup GPT: {e}"))?;
    if tail != plan.new_tail {
        return Err("backup GPT tail read-back differs from the plan".into());
    }
    Ok(tail)
}

fn scan_image(
    device: &mut impl SectorDevice,
    buffer: &mut [u8],
    size: u64,
    expected_digest: [u8; 32],
    edits: Option<&[Edit; 3]>,
    state: &FlashState,
) -> Result<(), String> {
    let mut digest = Sha256::new();
    let mut offset = 0;
    while offset < size {
        let len = (size - offset).min(buffer.len() as u64) as usize;
        let bytes = &mut buffer[..len];
        device
            .read_exact_at(offset, bytes)
            .map_err(|e| format!("reading the image at byte {offset}: {e}"))?;
        if let Some(edits) = edits {
            for edit in edits
                .iter()
                .filter(|edit| (offset..offset + len as u64).contains(&edit.offset))
            {
                let sector = &mut bytes[(edit.offset - offset) as usize..][..SECTOR_LEN];
                if sector != edit.after {
                    return Err(format!(
                        "GPT sector at byte {} read-back differs from the plan",
                        edit.offset
                    ));
                }
                // Canonicalize only the exactly matched edits so the original digest covers every other byte.
                sector.copy_from_slice(&edit.before);
            }
        }
        digest.update(bytes);
        offset += len as u64;
        if edits.is_none() || offset < size {
            let base = if edits.is_some() { size } else { 0 };
            state
                .finalizing_bytes
                .store(base + offset, Ordering::SeqCst);
        }
    }
    let actual: [u8; 32] = digest.finalize().into();
    if actual != expected_digest {
        return Err(if edits.is_some() {
            "the final written image does not match the relocation plan"
        } else {
            "the original written image changed after writing the backup GPT"
        }
        .into());
    }
    Ok(())
}

fn verify_final_pair(
    device: &mut impl SectorDevice,
    plan: &Plan,
    sectors: u64,
) -> Result<(), String> {
    let tail = read_tail(device, plan)?;
    let primary_sector = read_region(device, SECTOR, SECTOR_LEN)
        .map_err(|e| format!("reading the final primary GPT: {e}"))?;
    if primary_sector != plan.edits[1].after {
        return Err("final primary GPT read-back differs from the plan".into());
    }
    let primary = parse_header(&primary_sector)?;
    let backup = parse_header(&tail[tail.len() - SECTOR_LEN..])?;
    validate_pair(&primary, &backup, sectors)?;
    let array = read_region(device, plan.array.offset, plan.array.bytes.len())
        .map_err(|e| format!("reading the final primary GPT entries: {e}"))?;
    if array != plan.array.bytes || array != tail[..array.len()] {
        return Err("final GPT entry arrays differ from the relocation plan".into());
    }
    validate_array(&primary, &array[..primary.array_bytes()? as usize])?;
    Ok(())
}

pub(crate) mod test_support;
mod tests;
