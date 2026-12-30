// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! QDL flash orchestration: connect to EDL device via USB, upload firehose programmer via Sahara, configure
//! Firehose and program partitions from rawprogram0.xml, apply patch0.xml patches, then reset the device.

use std::fs;
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use armbian_write_conf::verify_bare_ext4_layout;
use indexmap::IndexMap;
use qdl::parsers::{firehose_parser_ack_nak, firehose_parser_configure_response};
use qdl::sahara::{sahara_run, SaharaMode};
use qdl::types::{FirehoseConfiguration, FirehoseResetMode, QdlBackend, QdlDevice};
use qdl::{
    firehose_configure, firehose_patch, firehose_read, firehose_reset, firehose_set_bootable,
    firehose_write_getack, setup_target_device,
};
use xmltree::{Element, XMLNode};

use super::extract::{resolve_flash_file, FIREHOSE_ELF, PATCH_XML, PROVISION_XML, RAWPROGRAM_XML};
use super::link::{Board, BoardLink, Phase};
use super::program::{program_in_pieces, ImageReader, ProgramError, Target};
use super::provision::ProvisionSource;
use super::{
    QdlStorage, QDL_CANCELLED_ERROR, SECTOR_SIZE_UFS, STAGE_COMPLETE, STAGE_CONFIGURING,
    STAGE_CONNECTING, STAGE_FIREHOSE, STAGE_PARTITION_PREFIX, STAGE_PATCHING, STAGE_PROVISIONING,
    STAGE_RESETTING, STAGE_SAHARA, TAG_QDL_AUTOCONFIG_FAILED, TAG_QDL_CONNECTION_FAILED,
    TAG_QDL_ERROR, TAG_QDL_PERMISSION_DENIED, TAG_QDL_UFS_BLANK, UFS_MAX_LUNS, UFS_PARTITION_LABEL,
};
use crate::config::flash::QDL_MAX_BLOCK_BYTES;
use crate::flash::FlashState;
use crate::utils::{tagged, TAG_IMAGE_INVALID};
use crate::{log_error, log_info, log_warn};

pub fn qdl_flash(
    flash_dir: &Path,
    plan: &TarProgram,
    device_path: &str,
    state: Arc<FlashState>,
) -> Result<(), String> {
    check_cancelled(&state)?;
    state.qdl.is_active.store(true, Ordering::SeqCst);

    let elf_path = flash_dir.join(FIREHOSE_ELF);
    let mut device = connect_and_configure(device_path, &elf_path, plan.storage, &state)?;

    check_cancelled(&state)?;
    write_archive(&mut device, flash_dir, plan, &state)?;

    // --- Stage 6: Reset device ---
    update_qdl_stage(&state, STAGE_RESETTING);
    log_info!("qdl::flash", "Resetting device...");

    device.reset_on_drop = false;
    firehose_reset(&mut device, &FirehoseResetMode::Reset, 0)
        .map_err(|e| {
            log_warn!("qdl::flash", "Device reset failed (non-fatal): {}", e);
        })
        .ok();

    update_qdl_stage(&state, STAGE_COMPLETE);
    log_info!("qdl::flash", "QDL flash completed successfully");

    Ok(())
}

fn write_archive(
    device: &mut Board,
    flash_dir: &Path,
    plan: &TarProgram,
    state: &Arc<FlashState>,
) -> Result<(), String> {
    update_qdl_stage(state, STAGE_FIREHOSE);
    match program_partitions(device, plan, state) {
        Err(ProgramError::Refused(reason)) if plan.storage == QdlStorage::Ufs => {
            // The module lacks the first LUN of the archive. The archive fills every LUN of its layout.
            let layout = flash_dir.join(PROVISION_XML);
            if !layout.exists() {
                return Err(tagged(TAG_QDL_UFS_BLANK, reason));
            }
            check_cancelled(state)?;
            update_qdl_stage(state, STAGE_PROVISIONING);
            provision_ufs(device, &layout)?;
            check_cancelled(state)?;
            update_qdl_stage(state, STAGE_FIREHOSE);
            state.written_bytes.store(0, Ordering::SeqCst);
            program_partitions(device, plan, state)
        }
        result => result,
    }
    .map_err(|e| e.to_string())?;

    let patches = xml_files(flash_dir, PATCH_XML, plan.storage);
    if !patches.is_empty() {
        check_cancelled(state)?;
        update_qdl_stage(state, STAGE_PATCHING);
        for path in &patches {
            log_info!("qdl::flash", "Applying patches from {}...", path.display());
            patch_from_xml(device, path)?;
        }
    }

    if let Some(lun) = plan.boot_lun() {
        log_info!("qdl::flash", "Making LUN {lun} bootable");
        firehose_set_bootable(device, lun)
            .map_err(|e| tagged(TAG_QDL_ERROR, format!("No bootable LUN: {e:#}")))?;
    }
    Ok(())
}

/// Flash a whole `.img` to UFS via one raw Firehose write to LUN 0 sector 0
/// (`edl-ng --memory ufs write-sector 0 <img>` equivalent).
pub fn qdl_flash_ufs(
    image_path: &Path,
    elf_path: &Path,
    device_path: &str,
    provision: ProvisionSource,
    state: Arc<FlashState>,
) -> Result<(), String> {
    // Refused before connecting, so an empty image can never reach the NAK-means-provision path.
    let img_len = crate::utils::ensure_regular_nonempty(image_path)?;
    check_cancelled(&state)?;

    state.qdl.is_active.store(true, Ordering::SeqCst);

    let mut device = connect_and_configure(device_path, elf_path, QdlStorage::Ufs, &state)?;

    check_cancelled(&state)?;
    update_qdl_stage(&state, STAGE_FIREHOSE);

    let sector_size = QdlStorage::Ufs.sector_size();
    let num_sectors = raw_num_sectors(img_len, sector_size);
    let total_bytes = num_sectors as u64 * sector_size as u64;
    state.qdl.partitions_total.store(1, Ordering::SeqCst);
    state.total_bytes.store(total_bytes, Ordering::SeqCst);
    update_qdl_stage(
        &state,
        &format!("{STAGE_PARTITION_PREFIX}{UFS_PARTITION_LABEL}"),
    );

    log_info!(
        "qdl::flash",
        "Writing {} bytes ({} sectors) to UFS...",
        img_len,
        num_sectors
    );

    if let Err(e) = write_ufs_image(&mut device, image_path, img_len, &state) {
        // A program NAK on UFS means the module has no LUN 0 (a brand-new, unprovisioned module):
        // provision it in-session, then retry the write once.
        if matches!(e, ProgramError::Refused(_)) {
            match provision {
                ProvisionSource::Ready(prov) => {
                    check_cancelled(&state)?;
                    update_qdl_stage(&state, STAGE_PROVISIONING);
                    provision_ufs(&mut device, &prov)?;
                    check_cancelled(&state)?;
                    update_qdl_stage(&state, STAGE_FIREHOSE);
                    state.written_bytes.store(0, Ordering::SeqCst);
                    write_ufs_image(&mut device, image_path, img_len, &state).map_err(|e| {
                        format!("Failed to write UFS image after provisioning: {e}")
                    })?;
                }
                ProvisionSource::Absent => {
                    return Err(tagged(TAG_QDL_UFS_BLANK, format!("Failed to write UFS image: {e} The UFS module is likely unprovisioned (no LUN 0); provision it before flashing.")));
                }
                ProvisionSource::Unavailable(reason) => {
                    return Err(tagged(TAG_QDL_UFS_BLANK, format!("Failed to write UFS image: {e} The module looks unprovisioned and auto-provisioning could not run: {reason}")));
                }
            }
        } else {
            return Err(format!("Failed to write UFS image: {e}"));
        }
    }

    state.qdl.partitions_written.store(1, Ordering::SeqCst);
    state.written_bytes.store(total_bytes, Ordering::SeqCst);

    update_qdl_stage(&state, STAGE_RESETTING);
    log_info!("qdl::flash", "Resetting device...");
    device.reset_on_drop = false;
    firehose_reset(&mut device, &FirehoseResetMode::Reset, 0)
        .map_err(|e| {
            log_warn!("qdl::flash", "Device reset failed (non-fatal): {}", e);
        })
        .ok();

    update_qdl_stage(&state, STAGE_COMPLETE);
    log_info!("qdl::flash", "QDL UFS flash completed successfully");
    Ok(())
}

/// Sectors needed to hold `len` bytes, rounding the final partial sector up.
fn raw_num_sectors(len: u64, sector: usize) -> usize {
    len.div_ceil(sector as u64) as usize
}

fn write_ufs_image(
    device: &mut Board,
    image_path: &Path,
    image_len: u64,
    state: &Arc<FlashState>,
) -> Result<(), ProgramError> {
    let file = fs::File::open(image_path)
        .map_err(|e| ProgramError::Failed(format!("Failed to open image: {e}")))?;
    let progress_state = state.clone();
    let stop = device.rw.stop.clone();
    let mut reader = ImageReader::new(file, image_len, state.clone(), stop, move |sent| {
        progress_state.written_bytes.store(sent, Ordering::SeqCst);
    });
    let target = Target {
        label: "system",
        sectors: raw_num_sectors(image_len, device.fh_cfg.storage_sector_size),
        slot: 0,
        phys_part_idx: 0,
        start_sector: "0",
    };
    program_in_pieces(device, &mut reader, &target)
}

/// Provision a blank UFS module in the current session from the qcombin `<ufs>` descriptor.
/// Configures with SkipStorageInit (a blank module has no LUN to init), sends each `<ufs>`
/// command, then re-initialises storage so the new LUN 0 is writable.
fn provision_ufs(device: &mut Board, xml_path: &Path) -> Result<(), String> {
    let commands = super::provision::parse_ufs_commands(xml_path)?;
    log_info!(
        "qdl::flash",
        "Provisioning UFS ({} commands) from {}",
        commands.len(),
        xml_path.display()
    );

    firehose_configure(device, true).map_err(|e| format!("Provision configure failed: {e:#}"))?;
    firehose_read(device, firehose_parser_ack_nak)
        .map_err(|e| format!("Provision configure handshake failed: {e:#}"))?;

    for cmd in &commands {
        let mut packet = build_ufs_packet(cmd);
        firehose_write_getack(
            device,
            &mut packet,
            "send UFS provisioning command".to_string(),
        )
        .map_err(|e| format!("UFS provisioning command failed: {e:#}"))?;
    }

    firehose_configure(device, false)
        .map_err(|e| format!("Post-provision configure failed: {e:#}"))?;
    firehose_read(device, firehose_parser_ack_nak)
        .map_err(|e| format!("Post-provision configure handshake failed: {e:#}"))?;

    log_info!("qdl::flash", "UFS provisioning complete");
    Ok(())
}

/// Serialise one `<ufs>` command into a Firehose `<data>` packet.
fn build_ufs_packet(attrs: &[(String, String)]) -> Vec<u8> {
    let mut s = String::from("<?xml version=\"1.0\" ?>\n<data>\n  <ufs");
    for (k, v) in attrs {
        s.push(' ');
        s.push_str(k);
        s.push_str("=\"");
        s.push_str(v);
        s.push('"');
    }
    s.push_str(" />\n</data>");
    s.into_bytes()
}

/// The crate names the serial number in its errors, and logs get published with bug reports.
fn open_failed(error: &str, serial: Option<&str>) -> String {
    let error = serial.map_or_else(|| error.to_string(), |sn| error.replace(sn, "(hidden)"));
    let lowercase = error.to_lowercase();
    let denied = ["errno 13", "permission denied", "access denied"];
    let tag = if denied.iter().any(|text| lowercase.contains(text)) {
        TAG_QDL_PERMISSION_DENIED
    } else {
        TAG_QDL_CONNECTION_FAILED
    };
    tagged(tag, error)
}

/// Connect, upload the firehose programmer from `elf_path`, and configure Firehose for `storage`.
fn connect_and_configure(
    device_path: &str,
    elf_path: &Path,
    storage: QdlStorage,
    state: &Arc<FlashState>,
) -> Result<Board, String> {
    update_qdl_stage(state, STAGE_CONNECTING);
    log_info!(
        "qdl::flash",
        "Connecting to EDL device {:?}...",
        device_path
    );

    let serial = super::detect::resolve_edl_serial(device_path).map_err(|e| {
        log_error!("qdl::flash", "Refusing EDL target {:?}: {}", device_path, e);
        e
    })?;
    log_info!(
        "qdl::flash",
        "EDL target {:?} found, serial readable: {}",
        device_path,
        serial.is_some()
    );

    let rw_channel = setup_target_device(QdlBackend::Usb, serial.clone(), None)
        .map_err(|e| open_failed(&format!("{e:#}"), serial.as_deref()))?;

    let mut device = QdlDevice {
        rw: Box::new(BoardLink::new(rw_channel, state.clone())),
        fh_cfg: FirehoseConfiguration {
            storage_type: storage.firehose_type(),
            storage_sector_size: storage.sector_size(),
            bypass_storage: false,
            backend: QdlBackend::Usb,
            skip_firehose_log: true,
            verbose_firehose: false,
            ..Default::default()
        },
        reset_on_drop: false,
    };
    log_info!("qdl::flash", "Connected to EDL device");

    check_cancelled(state)?;
    update_qdl_stage(state, STAGE_SAHARA);
    log_info!("qdl::flash", "Starting Sahara handshake...");

    // Reading the chip serial number initiates the Sahara HELLO exchange.
    sahara_run(
        &mut device,
        SaharaMode::Command,
        Some(qdl::sahara::SaharaCmdModeCmd::ReadSerialNum),
        &mut [],
        vec![],
        false,
    )
    .map_err(|e| {
        tagged(
            TAG_QDL_CONNECTION_FAILED,
            format!("Sahara handshake failed: {e:#}"),
        )
    })?;

    // Best effort: it says which key the loader must be signed with.
    let key_hash = sahara_run(
        &mut device,
        SaharaMode::Command,
        Some(qdl::sahara::SaharaCmdModeCmd::ReadOemKeyHash),
        &mut [],
        vec![],
        false,
    );
    match key_hash {
        Ok(hash) => log_info!("qdl::flash", "OEM key hash: {}", hex::encode(hash)),
        Err(e) => log_info!("qdl::flash", "OEM key hash not given: {e:#}"),
    }
    log_info!("qdl::flash", "Uploading firehose programmer...");
    let elf_data =
        fs::read(elf_path).map_err(|e| format!("Failed to read firehose programmer: {}", e))?;
    upload_loader(&mut device, elf_data)?;
    log_info!("qdl::flash", "Firehose programmer uploaded successfully");

    // Once the programmer is up, dropping the device should reset it.
    device.reset_on_drop = true;
    device.rw.phase = Phase::Listening;

    check_cancelled(state)?;
    update_qdl_stage(state, STAGE_CONFIGURING);
    log_info!("qdl::flash", "Configuring Firehose protocol...");
    configure(&mut device)?;
    log_info!("qdl::flash", "Firehose configured successfully");

    Ok(device)
}

fn upload_loader(device: &mut Board, loader: Vec<u8>) -> Result<(), String> {
    device.rw.forget_loading();
    sahara_run(
        device,
        SaharaMode::WaitingForImage,
        None,
        &mut [Some(loader)],
        vec![],
        false,
    )
    .map_err(|e| {
        let refusal = device.rw.loader_refusal();
        let detail = refusal.map_or_else(String::new, |refusal| format!(" ({refusal})"));
        // A bad cable gets the loader refused too, and the board must lose power before it listens again.
        tagged(
            TAG_QDL_CONNECTION_FAILED,
            format!("Sahara upload failed: {e:#}{detail}"),
        )
    })
    .map(drop)
}

fn configure(device: &mut Board) -> Result<(), String> {
    firehose_read(device, firehose_parser_ack_nak).map_err(|e| {
        tagged(
            TAG_QDL_CONNECTION_FAILED,
            format!("Failed to read firehose welcome: {e:#}"),
        )
    })?;
    device.rw.phase = Phase::Answering;
    let refused = |e| {
        tagged(
            TAG_QDL_ERROR,
            format!("Firehose configuration failed: {e:#}"),
        )
    };
    firehose_configure(device, false).map_err(refused)?;
    // The crate can take a late welcome line for the answer. Only the real one sets this again.
    device.fh_cfg.send_buffer_size = 0;
    firehose_read(device, |device, attrs| {
        let attrs = usable_blocks(attrs, device.fh_cfg.storage_sector_size);
        firehose_parser_configure_response(device, &attrs)
    })
    .map_err(refused)?;
    if device.fh_cfg.send_buffer_size == 0 {
        let reason = "The board did not give a usable block size";
        return Err(tagged(TAG_QDL_ERROR, reason));
    }
    Ok(())
}

/// The crate would send blocks as large as the board takes: too much for one USB write, or a panic on part of a sector.
fn usable_blocks(attrs: &IndexMap<String, String>, sector: usize) -> IndexMap<String, String> {
    let mut attrs = attrs.clone();
    for name in [
        "MaxPayloadSizeToTargetInBytes",
        "MaxPayloadSizeToTargetInBytesSupported",
    ] {
        if let Some(size) = attrs.get_mut(name) {
            if let Ok(bytes) = size.parse::<usize>() {
                *size = (bytes.min(QDL_MAX_BLOCK_BYTES) / sector * sector).to_string();
            }
        }
    }
    attrs
}

pub struct InjectableRootfs {
    path: PathBuf,
    window_bytes: u64,
}

impl InjectableRootfs {
    pub fn preflight(&self, config: &crate::autoconfig::AutoconfigConfig) -> Result<(), String> {
        crate::autoconfig::preflight_bare_profile(&self.path, config)
            .map_err(|e| format!("{TAG_QDL_AUTOCONFIG_FAILED} {e}"))
    }

    pub fn inject(&self, profile: &crate::autoconfig::ResolvedProfile) -> Result<(), String> {
        let apply = || {
            if check_plain_file(&self.path)? > self.window_bytes {
                return Err("Rootfs no longer fits in the Firehose write window".to_string());
            }
            crate::autoconfig::inject_into_bare_ext4_image(&self.path, profile)?;
            if check_plain_file(&self.path)? > self.window_bytes {
                return Err(
                    "Rootfs grew beyond the Firehose write window after injection".to_string(),
                );
            }
            Ok(())
        };
        apply().map_err(|e| format!("{TAG_QDL_AUTOCONFIG_FAILED} {e}"))
    }
}

fn parse_xml(xml_path: &Path) -> Result<Element, String> {
    let name = xml_path.file_name().unwrap_or_default().to_string_lossy();
    let xml_data = fs::read(xml_path).map_err(|e| format!("Failed to read {name}: {e}"))?;
    Element::parse(&xml_data[..]).map_err(|e| format!("Failed to parse {name}: {e}"))
}

fn program_elements(xml: &Element) -> impl Iterator<Item = &Element> {
    xml.children.iter().filter_map(|n| match n {
        XMLNode::Element(e) if e.name.eq_ignore_ascii_case("program") => Some(e),
        _ => None,
    })
}

// None for an entry with no file; an error when the name leaves the extraction.
fn program_file(
    extract_root: &Path,
    flash_dir: &Path,
    attrs: &IndexMap<String, String>,
) -> Result<Option<PathBuf>, String> {
    let filename = attrs.get("filename").map(|s| s.as_str()).unwrap_or("");
    if filename.is_empty() {
        return Ok(None);
    }
    resolve_flash_file(extract_root, flash_dir, filename).map(Some)
}

// The rootfs is written in place, so it must be a plain file owned by the extraction alone.
fn check_plain_file(path: &Path) -> Result<u64, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Failed to stat rootfs {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("Rootfs {} is not a regular file", path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(format!("Rootfs {} has other hard links", path.display()));
        }
    }
    Ok(meta.len())
}

struct ProgramGeometry {
    sectors: usize,
    sector_size: usize,
    window_bytes: u64,
    offset_bytes: u64,
    injectable: bool,
}

impl ProgramGeometry {
    fn parse(attrs: &IndexMap<String, String>, sector_size: usize) -> Result<Self, String> {
        let sectors = attrs
            .get("num_partition_sectors")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let offset = attrs
            .get("file_sector_offset")
            .map_or(Some(0), |s| s.parse::<u32>().ok());
        let declared_size = attrs
            .get("SECTOR_SIZE_IN_BYTES")
            .map_or(Some(sector_size), |s| s.parse::<usize>().ok());
        let flag_off = |key: &str| {
            attrs
                .get(key)
                .is_none_or(|s| s == "0" || s.eq_ignore_ascii_case("false"))
        };
        // The archive has one sector size. An entry may describe another, but never changes the write window.
        let window_bytes = sectors
            .checked_mul(sector_size)
            .ok_or_else(|| "TAR program sector count overflows its write window".to_string())?
            as u64;
        let offset_bytes = u64::from(offset.unwrap_or(0))
            .checked_mul(sector_size as u64)
            .ok_or_else(|| "TAR program file offset overflows".to_string())?;
        Ok(Self {
            sectors,
            sector_size,
            window_bytes,
            offset_bytes,
            injectable: offset == Some(0)
                && declared_size == Some(sector_size)
                && flag_off("sparse")
                && flag_off("readbackverify")
                && flag_off("read_back_verify"),
        })
    }

    /// Bytes `path` has for this partition, never none.
    fn data_len(&self, path: &Path) -> Result<u64, String> {
        let len = crate::utils::ensure_regular_nonempty(path)?;
        match len.saturating_sub(self.offset_bytes) {
            0 => {
                let reason = format!("{} ends before its partition starts", path.display());
                Err(tagged(TAG_IMAGE_INVALID, reason))
            }
            left => Ok(left),
        }
    }

    /// Sectors `path` fills, never past the partition. What follows them keeps its old content, as on an SD card.
    fn data_sectors(&self, path: &Path) -> Result<usize, String> {
        let needed = raw_num_sectors(self.data_len(path)?, self.sector_size);
        Ok(needed.min(self.sectors))
    }
}

struct ProgramEntry {
    file: Option<PathBuf>,
    label: String,
    display_label: String,
    geometry: ProgramGeometry,
    slot: u8,
    phys_part_idx: u8,
    start_sector: String,
}

/// The first file of a kind, or one for each LUN of a UFS module. LUN 0 has the system and comes last:
/// a flash that stops there leaves a board with all of its firmware.
fn xml_files(flash_dir: &Path, first: &str, storage: QdlStorage) -> Vec<PathBuf> {
    let luns = match storage {
        QdlStorage::Emmc => 0..0,
        QdlStorage::Ufs => 1..UFS_MAX_LUNS,
    };
    luns.chain([0])
        .map(|lun| flash_dir.join(first.replace('0', &lun.to_string())))
        .filter(|path| path.exists())
        .collect()
}

/// UFS when every entry counts in 4096 byte sectors.
fn archive_storage(xml: &Element) -> QdlStorage {
    let ufs_sector = SECTOR_SIZE_UFS.to_string();
    let mut sizes = program_elements(xml)
        .map(|element| element.attributes.get("SECTOR_SIZE_IN_BYTES"))
        .peekable();
    if sizes.peek().is_some() && sizes.all(|size| size == Some(&ufs_sector)) {
        QdlStorage::Ufs
    } else {
        QdlStorage::Emmc
    }
}

pub struct TarProgram {
    storage: QdlStorage,
    entries: Vec<ProgramEntry>,
    total_bytes: u64,
}

impl TarProgram {
    pub fn read(flash_dir: &Path, extract_root: &Path) -> Result<Self, String> {
        let storage = archive_storage(&parse_xml(&flash_dir.join(RAWPROGRAM_XML))?);
        let sector_size = storage.sector_size();
        let files = xml_files(flash_dir, RAWPROGRAM_XML, storage)
            .iter()
            .map(|path| parse_xml(path))
            .collect::<Result<Vec<_>, _>>()?;
        let mut entries = Vec::new();
        let mut total_bytes = 0_u64;
        for element in files.iter().flat_map(program_elements) {
            let attrs = &element.attributes;
            let value = |key: &str| attrs.get(key).map(String::as_str).unwrap_or_default();
            let mut file = program_file(extract_root, flash_dir, attrs)?;
            let geometry = ProgramGeometry::parse(attrs, sector_size)?;
            let label = value("label");
            let filename = value("filename");
            if let Some(path) = &file {
                match fs::metadata(path) {
                    Err(e) if geometry.sectors > 0 => {
                        let reason = format!("{filename} is missing from the archive: {e}");
                        return Err(tagged(TAG_IMAGE_INVALID, reason));
                    }
                    Ok(meta) if geometry.sectors == 0 && meta.len() > 0 => {
                        let reason = format!("{filename} has data but no sector count");
                        return Err(tagged(TAG_IMAGE_INVALID, reason));
                    }
                    Ok(meta) if meta.len() > 0 => {
                        let sectors = geometry.data_sectors(path)?;
                        total_bytes = total_bytes
                            .checked_add(sectors as u64 * sector_size as u64)
                            .ok_or_else(|| "TAR program total write size overflows".to_string())?;
                    }
                    _ => {
                        log_warn!(
                            "qdl::flash",
                            "Skipping {filename}, nothing to write (partition: {label})"
                        );
                        file = None;
                    }
                }
            }
            entries.push(ProgramEntry {
                file,
                label: label.to_string(),
                display_label: if label.is_empty() { filename } else { label }.to_string(),
                geometry,
                slot: value("slot").parse().unwrap_or(0),
                phys_part_idx: value("physical_partition_number").parse().unwrap_or(0),
                start_sector: attrs
                    .get("start_sector")
                    .map_or("0", String::as_str)
                    .to_string(),
            });
        }
        if total_bytes == 0 {
            let reason = "The archive has nothing to write";
            return Err(tagged(TAG_IMAGE_INVALID, reason));
        }
        Ok(Self {
            storage,
            entries,
            total_bytes,
        })
    }

    /// The LUN a UFS board loads its first boot stage from.
    fn boot_lun(&self) -> Option<u8> {
        self.entries
            .iter()
            .filter(|_| self.storage == QdlStorage::Ufs)
            .find(|entry| entry.file.is_some() && entry.label == "xbl_a")
            .map(|entry| entry.phys_part_idx)
    }

    /// The rootfs a profile can be written into, or why this archive has none.
    pub fn injectable_rootfs(&self) -> Result<InjectableRootfs, String> {
        let mut candidates = self
            .entries
            .iter()
            .filter(|entry| entry.label.eq_ignore_ascii_case("rootfs"));
        let (Some(rootfs), None) = (candidates.next(), candidates.next()) else {
            return Err("The archive does not hold exactly one rootfs partition".to_string());
        };
        if !rootfs.geometry.injectable {
            return Err("The rootfs is sparse, read back or split".to_string());
        }
        let Some(path) = &rootfs.file else {
            return Err("The rootfs file is missing from the archive".to_string());
        };
        let window_bytes = rootfs.geometry.window_bytes;
        if check_plain_file(path)? > window_bytes {
            return Err("The rootfs is larger than its partition".to_string());
        }
        if self.entries.iter().any(|other| {
            !std::ptr::eq(rootfs, other)
                && other.geometry.sectors > 0
                && other.file.as_ref() == Some(path)
        }) {
            return Err("Another partition uses the rootfs file".to_string());
        }
        verify_bare_ext4_layout(path)
            .map_err(|e| format!("The rootfs cannot take a profile: {e}"))?;
        Ok(InjectableRootfs {
            path: path.clone(),
            window_bytes,
        })
    }
}

fn program_partitions(
    device: &mut Board,
    plan: &TarProgram,
    state: &Arc<FlashState>,
) -> Result<(), ProgramError> {
    let failed = ProgramError::Failed;
    let entries = plan.entries.iter().filter_map(|entry| {
        entry
            .file
            .as_ref()
            .filter(|_| entry.geometry.sectors > 0)
            .map(|path| (entry, path))
    });
    let total_entries = entries.clone().count() as u64;
    state
        .qdl
        .partitions_total
        .store(total_entries, Ordering::SeqCst);
    state.total_bytes.store(plan.total_bytes, Ordering::SeqCst);
    log_info!("qdl::flash", "Programming {total_entries} partitions...");

    let mut bytes_written = 0;
    for (partition_idx, (entry, path)) in entries.enumerate() {
        check_cancelled(state).map_err(failed)?;
        let label = &entry.display_label;
        update_qdl_stage(state, &format!("{STAGE_PARTITION_PREFIX}{label}"));
        state
            .qdl
            .partitions_written
            .store(partition_idx as u64, Ordering::SeqCst);
        let sectors = entry.geometry.data_sectors(path).map_err(failed)?;
        log_info!(
            "qdl::flash",
            "Programming partition: {label} (file: {}, sectors: {sectors} of {})",
            path.display(),
            entry.geometry.sectors
        );
        let mut file = fs::File::open(path)
            .map_err(|e| failed(format!("Failed to open {}: {e}", path.display())))?;
        if entry.geometry.offset_bytes > 0 {
            file.seek(SeekFrom::Start(entry.geometry.offset_bytes))
                .map_err(|e| failed(format!("Failed to seek in {}: {e}", path.display())))?;
        }
        let progress_state = state.clone();
        let base_bytes = bytes_written;
        let stop = device.rw.stop.clone();
        let len = entry.geometry.data_len(path).map_err(failed)?;
        let mut reader = ImageReader::new(file, len, state.clone(), stop, move |sent| {
            progress_state
                .written_bytes
                .store(base_bytes + sent, Ordering::SeqCst);
        });
        let target = Target {
            label,
            sectors,
            slot: entry.slot,
            phys_part_idx: entry.phys_part_idx,
            start_sector: &entry.start_sector,
        };
        program_in_pieces(device, &mut reader, &target).map_err(|e| {
            let text = format!("Failed to program partition {label}: {e}");
            match e {
                ProgramError::Refused(_) if partition_idx == 0 => ProgramError::Refused(text),
                _ => failed(text),
            }
        })?;
        bytes_written += sectors as u64 * entry.geometry.sector_size as u64;
        state.written_bytes.store(bytes_written, Ordering::SeqCst);
        log_info!("qdl::flash", "Partition {label} programmed successfully");
    }
    state
        .qdl
        .partitions_written
        .store(total_entries, Ordering::SeqCst);
    log_info!("qdl::flash", "All partitions programmed successfully");
    Ok(())
}

/// Apply the patches of one XML file via Firehose
fn patch_from_xml(device: &mut Board, patch_path: &Path) -> Result<(), String> {
    let xml = parse_xml(patch_path)?;

    let mut patch_count = 0;
    for node in &xml.children {
        if let XMLNode::Element(e) = node {
            if e.name.to_lowercase() == "patch" {
                // Apply only patches that target device storage (filename == "DISK").
                let filename = e
                    .attributes
                    .get("filename")
                    .map(|s| s.as_str())
                    .unwrap_or("");
                if filename != "DISK" {
                    continue;
                }

                let byte_off: u64 = e
                    .attributes
                    .get("byte_offset")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let slot: u8 = e
                    .attributes
                    .get("slot")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let phys_part_idx: u8 = e
                    .attributes
                    .get("physical_partition_number")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let size: u64 = e
                    .attributes
                    .get("size_in_bytes")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let start_sector = e
                    .attributes
                    .get("start_sector")
                    .map(|s| s.as_str())
                    .unwrap_or("0");
                let value = e.attributes.get("value").map(|s| s.as_str()).unwrap_or("");

                firehose_patch(
                    device,
                    byte_off,
                    slot,
                    phys_part_idx,
                    size,
                    start_sector,
                    value,
                )
                .map_err(|e| format!("Patch command failed: {}", e))?;

                patch_count += 1;
            }
        }
    }

    log_info!("qdl::flash", "Applied {} patches", patch_count);
    Ok(())
}

/// Update the QDL stage name in the shared flash state
pub(crate) fn update_qdl_stage(state: &FlashState, stage: &str) {
    let mut s = state.qdl.stage.lock().unwrap_or_else(|p| p.into_inner());
    *s = stage.to_string();
}

/// Check if the operation has been cancelled and return an error if so
pub(crate) fn check_cancelled(state: &FlashState) -> Result<(), String> {
    if state.is_cancelled.load(Ordering::SeqCst) {
        log_info!("qdl::flash", "Operation cancelled by user");
        Err(QDL_CANCELLED_ERROR.to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/qdl/flash/board_tests.rs"]
mod board_tests;

#[cfg(test)]
#[path = "../../../tests/backend/qdl/flash/mod.rs"]
mod tests;
