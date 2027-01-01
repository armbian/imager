// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! QDL flash orchestration: connect to EDL device via USB, upload firehose programmer via Sahara, configure
//! Firehose and program partitions from rawprogram0.xml, apply patch0.xml patches, then reset the device.

use std::error::Error as StdError;
use std::fmt::Display;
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
    firehose_configure, firehose_patch, firehose_read, firehose_reset, firehose_write_getack,
    setup_target_device,
};
use xmltree::{Element, XMLNode};

use super::extract::{resolve_flash_file, FIREHOSE_ELF, PATCH_XML, RAWPROGRAM_XML};
use super::link::{code_of, explain, Board, BoardLink, Phase};
use super::program::{program_in_pieces, ImageReader, ProgramError, Target};
use super::provision::ProvisionSource;
use super::{
    cancelled, failed, QdlStorage, STAGE_COMPLETE, STAGE_CONFIGURING, STAGE_CONNECTING,
    STAGE_FIREHOSE, STAGE_PARTITION_PREFIX, STAGE_PATCHING, STAGE_PROVISIONING, STAGE_RESETTING,
    STAGE_SAHARA, UFS_PARTITION_LABEL,
};
use crate::config::flash::QDL_MAX_BLOCK_BYTES;
use crate::errors::{AppError, ErrorCode};
use crate::flash::FlashState;
use crate::utils::{check_image, check_raw_image};
use crate::{log_error, log_info, log_warn};

pub fn qdl_flash(
    flash_dir: &Path,
    plan: &TarProgram,
    device_path: &str,
    state: Arc<FlashState>,
) -> Result<(), AppError> {
    check_cancelled(&state)?;
    state.qdl.is_active.store(true, Ordering::SeqCst);

    let elf_path = flash_dir.join(FIREHOSE_ELF);
    let mut device = connect_and_configure(device_path, &elf_path, QdlStorage::Emmc, &state)?;

    check_cancelled(&state)?;
    update_qdl_stage(&state, STAGE_FIREHOSE);
    program_partitions(&mut device, plan, &state)?;

    // --- Stage 5: Apply patches from patch0.xml ---
    let patch_path = flash_dir.join(PATCH_XML);
    if patch_path.exists() {
        check_cancelled(&state)?;
        update_qdl_stage(&state, STAGE_PATCHING);
        log_info!("qdl::flash", "Applying patches from patch0.xml...");
        patch_from_xml(&mut device, &patch_path)?;
    }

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

/// Flash a whole `.img` to UFS via one raw Firehose write to LUN 0 sector 0
/// (`edl-ng --memory ufs write-sector 0 <img>` equivalent).
pub fn qdl_flash_ufs(
    image_path: &Path,
    elf_path: &Path,
    device_path: &str,
    provision: ProvisionSource,
    state: Arc<FlashState>,
) -> Result<(), AppError> {
    // Refused before connecting, so an empty image can never reach the NAK-means-provision path.
    let img_len = check_raw_image(image_path)?;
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

    match write_ufs_image(&mut device, image_path, img_len, &state) {
        Ok(()) => {}
        Err(ProgramError::Failed(e)) => return Err(e.context("Failed to write UFS image")),
        // A program NAK on UFS means the module has no LUN 0 (a brand-new, unprovisioned module):
        // provision it in-session, then retry the write once.
        Err(ProgramError::Refused(words)) => match provision {
            ProvisionSource::Ready(prov) => {
                check_cancelled(&state)?;
                update_qdl_stage(&state, STAGE_PROVISIONING);
                provision_ufs(&mut device, &prov)?;
                check_cancelled(&state)?;
                update_qdl_stage(&state, STAGE_FIREHOSE);
                state.written_bytes.store(0, Ordering::SeqCst);
                write_ufs_image(&mut device, image_path, img_len, &state).map_err(|e| {
                    e.into_error()
                        .context("Failed to write UFS image after provisioning")
                })?;
            }
            ProvisionSource::Absent => {
                let why = "The UFS module is likely unprovisioned (no LUN 0); provision it before flashing.";
                return Err(blank_module(&words, why));
            }
            ProvisionSource::Unavailable(reason) => {
                let why = "The module looks unprovisioned and auto-provisioning could not run";
                return Err(blank_module(&words, &format!("{why}: {reason}")));
            }
        },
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

fn blank_module(refusal: &str, why: &str) -> AppError {
    AppError::new(ErrorCode::QdlUfsBlank, format!("{refusal} {why}"))
        .context("Failed to write UFS image")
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
        .map_err(|e| ProgramError::Failed(failed(e).context("Failed to open image")))?;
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
fn provision_ufs(device: &mut Board, xml_path: &Path) -> Result<(), AppError> {
    let commands = super::provision::parse_ufs_commands(xml_path)?;
    log_info!(
        "qdl::flash",
        "Provisioning UFS ({} commands) from {}",
        commands.len(),
        xml_path.display()
    );

    firehose_configure(device, true)
        .map_err(|e| explain(e).context("Provision configure failed"))?;
    firehose_read(device, firehose_parser_ack_nak)
        .map_err(|e| explain(e).context("Provision configure handshake failed"))?;

    for cmd in &commands {
        let mut packet = build_ufs_packet(cmd);
        firehose_write_getack(
            device,
            &mut packet,
            "send UFS provisioning command".to_string(),
        )
        .map_err(|e| explain(e).context("UFS provisioning command failed"))?;
    }

    firehose_configure(device, false)
        .map_err(|e| explain(e).context("Post-provision configure failed"))?;
    firehose_read(device, firehose_parser_ack_nak)
        .map_err(|e| explain(e).context("Post-provision configure handshake failed"))?;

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
fn open_failed(error: &str, serial: Option<&str>) -> AppError {
    let error = serial.map_or_else(|| error.to_string(), |sn| error.replace(sn, "(hidden)"));
    let lowercase = error.to_lowercase();
    let denied = ["errno 13", "permission denied", "access denied"];
    let code = if denied.iter().any(|text| lowercase.contains(text)) {
        ErrorCode::QdlPermissionDenied
    } else {
        ErrorCode::QdlConnectionFailed
    };
    AppError::new(code, error)
}

/// Connect, upload the firehose programmer from `elf_path`, and configure Firehose for `storage`.
fn connect_and_configure(
    device_path: &str,
    elf_path: &Path,
    storage: QdlStorage,
    state: &Arc<FlashState>,
) -> Result<Board, AppError> {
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
        AppError::new(
            ErrorCode::QdlConnectionFailed,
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
        fs::read(elf_path).map_err(|e| failed(e).context("Failed to read firehose programmer"))?;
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

fn upload_loader(device: &mut Board, loader: Vec<u8>) -> Result<(), AppError> {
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
        AppError::new(
            ErrorCode::QdlConnectionFailed,
            format!("Sahara upload failed: {e:#}{detail}"),
        )
    })
    .map(drop)
}

/// Only a lost board has a code of its own here. A cancel is `code` too: the board must be selected again.
fn not_configured(code: ErrorCode, error: impl AsRef<dyn StdError> + Display) -> AppError {
    let code = match code_of(error.as_ref()) {
        Some(ErrorCode::QdlDisconnected) => ErrorCode::QdlDisconnected,
        _ => code,
    };
    AppError::new(code, format!("{error:#}"))
}

fn configure(device: &mut Board) -> Result<(), AppError> {
    firehose_read(device, firehose_parser_ack_nak).map_err(|e| {
        not_configured(ErrorCode::QdlConnectionFailed, e).context("Failed to read firehose welcome")
    })?;
    device.rw.phase = Phase::Answering;
    let refused =
        |e| not_configured(ErrorCode::QdlError, e).context("Firehose configuration failed");
    firehose_configure(device, false).map_err(refused)?;
    // The crate can take a late welcome line for the answer. Only the real one sets this again.
    device.fh_cfg.send_buffer_size = 0;
    firehose_read(device, |device, attrs| {
        let attrs = usable_blocks(attrs, device.fh_cfg.storage_sector_size);
        firehose_parser_configure_response(device, &attrs)
    })
    .map_err(refused)?;
    if device.fh_cfg.send_buffer_size == 0 {
        return Err(failed("The board did not give a usable block size"));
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

fn no_profile(why: impl Display) -> AppError {
    AppError::new(ErrorCode::QdlAutoconfigFailed, why)
}

pub struct InjectableRootfs {
    path: PathBuf,
    window_bytes: u64,
}

impl InjectableRootfs {
    pub fn preflight(&self, config: &crate::autoconfig::AutoconfigConfig) -> Result<(), AppError> {
        crate::autoconfig::preflight_bare_profile(&self.path, config)
    }

    pub fn inject(&self, profile: &crate::autoconfig::ResolvedProfile) -> Result<(), AppError> {
        if check_plain_file(&self.path)? > self.window_bytes {
            return Err(no_profile(
                "Rootfs no longer fits in the Firehose write window",
            ));
        }
        crate::autoconfig::inject_into_bare_rootfs(&self.path, profile)?;
        if check_plain_file(&self.path)? > self.window_bytes {
            return Err(no_profile(
                "Rootfs grew beyond the Firehose write window after injection",
            ));
        }
        Ok(())
    }
}

fn parse_xml(xml_path: &Path) -> Result<Element, AppError> {
    let name = xml_path.file_name().unwrap_or_default().to_string_lossy();
    let xml_data = fs::read(xml_path).map_err(|e| failed(format!("Failed to read {name}: {e}")))?;
    Element::parse(&xml_data[..]).map_err(|e| failed(format!("Failed to parse {name}: {e}")))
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
) -> Result<Option<PathBuf>, AppError> {
    let filename = attrs.get("filename").map(|s| s.as_str()).unwrap_or("");
    if filename.is_empty() {
        return Ok(None);
    }
    resolve_flash_file(extract_root, flash_dir, filename).map(Some)
}

// The rootfs is written in place, so it must be a plain file owned by the extraction alone.
fn check_plain_file(path: &Path) -> Result<u64, AppError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| no_profile(format!("Failed to stat rootfs {}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(no_profile(format!(
            "Rootfs {} is not a regular file",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(no_profile(format!(
                "Rootfs {} has other hard links",
                path.display()
            )));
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
    fn parse(attrs: &IndexMap<String, String>, sector_size: usize) -> Result<Self, AppError> {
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
        // The TAR writer always configures eMMC. XML may describe a different sector size, but never changes the write window.
        let window_bytes = sectors
            .checked_mul(sector_size)
            .ok_or_else(|| failed("TAR program sector count overflows its write window"))?
            as u64;
        let offset_bytes = u64::from(offset.unwrap_or(0))
            .checked_mul(sector_size as u64)
            .ok_or_else(|| failed("TAR program file offset overflows"))?;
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
    fn data_len(&self, path: &Path) -> Result<u64, AppError> {
        let len = check_image(path)?;
        match len.saturating_sub(self.offset_bytes) {
            0 => {
                let reason = format!("{} ends before its partition starts", path.display());
                Err(AppError::new(ErrorCode::ImageInvalid, reason))
            }
            left => Ok(left),
        }
    }

    /// Sectors `path` fills, never past the partition. What follows them keeps its old content, as on an SD card.
    fn data_sectors(&self, path: &Path) -> Result<usize, AppError> {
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

pub struct TarProgram {
    entries: Vec<ProgramEntry>,
    total_bytes: u64,
}

impl TarProgram {
    pub fn read(flash_dir: &Path, extract_root: &Path) -> Result<Self, AppError> {
        let xml = parse_xml(&flash_dir.join(RAWPROGRAM_XML))?;
        let sector_size = QdlStorage::Emmc.sector_size();
        let mut entries = Vec::new();
        let mut total_bytes = 0_u64;
        for element in program_elements(&xml) {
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
                        return Err(AppError::new(ErrorCode::ImageInvalid, reason));
                    }
                    Ok(meta) if geometry.sectors == 0 && meta.len() > 0 => {
                        let reason = format!("{filename} has data but no sector count");
                        return Err(AppError::new(ErrorCode::ImageInvalid, reason));
                    }
                    Ok(meta) if meta.len() > 0 => {
                        let sectors = geometry.data_sectors(path)?;
                        total_bytes = total_bytes
                            .checked_add(sectors as u64 * sector_size as u64)
                            .ok_or_else(|| failed("TAR program total write size overflows"))?;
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
            return Err(AppError::new(ErrorCode::ImageInvalid, reason));
        }
        Ok(Self {
            entries,
            total_bytes,
        })
    }

    /// The rootfs a profile can be written into, or why this archive has none.
    pub fn injectable_rootfs(&self) -> Result<InjectableRootfs, AppError> {
        let mut candidates = self
            .entries
            .iter()
            .filter(|entry| entry.label.eq_ignore_ascii_case("rootfs"));
        let (Some(rootfs), None) = (candidates.next(), candidates.next()) else {
            return Err(no_profile(
                "The archive does not hold exactly one rootfs partition",
            ));
        };
        if !rootfs.geometry.injectable {
            return Err(no_profile("The rootfs is sparse, read back or split"));
        }
        let Some(path) = &rootfs.file else {
            return Err(no_profile("The rootfs file is missing from the archive"));
        };
        let window_bytes = rootfs.geometry.window_bytes;
        if check_plain_file(path)? > window_bytes {
            return Err(no_profile("The rootfs is larger than its partition"));
        }
        if self.entries.iter().any(|other| {
            !std::ptr::eq(rootfs, other)
                && other.geometry.sectors > 0
                && other.file.as_ref() == Some(path)
        }) {
            return Err(no_profile("Another partition uses the rootfs file"));
        }
        verify_bare_ext4_layout(path)
            .map_err(|e| no_profile(e).context("The rootfs cannot take a profile"))?;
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
) -> Result<(), AppError> {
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
    log_info!(
        "qdl::flash",
        "Programming {total_entries} partitions from {RAWPROGRAM_XML}..."
    );

    let mut bytes_written = 0;
    for (partition_idx, (entry, path)) in entries.enumerate() {
        check_cancelled(state)?;
        let label = &entry.display_label;
        update_qdl_stage(state, &format!("{STAGE_PARTITION_PREFIX}{label}"));
        state
            .qdl
            .partitions_written
            .store(partition_idx as u64, Ordering::SeqCst);
        let sectors = entry.geometry.data_sectors(path)?;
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
        let len = entry.geometry.data_len(path)?;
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
            e.into_error()
                .context(&format!("Failed to program partition {label}"))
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

/// Parse patch0.xml and apply patches via Firehose
fn patch_from_xml(device: &mut Board, patch_path: &Path) -> Result<(), AppError> {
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
                .map_err(|e| explain(e).context("Patch command failed"))?;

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
pub(crate) fn check_cancelled(state: &FlashState) -> Result<(), AppError> {
    if state.is_cancelled.load(Ordering::SeqCst) {
        log_info!("qdl::flash", "Operation cancelled by user");
        Err(cancelled())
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
