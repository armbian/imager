// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! QDL flash orchestration: connect to EDL device via USB, upload firehose programmer via Sahara, configure
//! Firehose and program partitions from rawprogram0.xml, apply patch0.xml patches, then reset the device.

use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use armbian_write_conf::verify_bare_ext4_layout;
use indexmap::IndexMap;
use qdl::parsers::{firehose_parser_ack_nak, firehose_parser_configure_response};
use qdl::sahara::{sahara_run, SaharaMode};
use qdl::types::{FirehoseConfiguration, FirehoseResetMode, QdlBackend, QdlDevice};
use qdl::{
    firehose_configure, firehose_patch, firehose_program_storage, firehose_read, firehose_reset,
    firehose_write_getack, setup_target_device,
};
use xmltree::{Element, XMLNode};

use super::extract::{resolve_flash_file, FIREHOSE_ELF, PATCH_XML, RAWPROGRAM_XML};
use super::link::{Board, BoardLink, Phase, StopReason};
use super::provision::ProvisionSource;
use super::{
    QdlStorage, QDL_CANCELLED_ERROR, STAGE_COMPLETE, STAGE_CONFIGURING, STAGE_CONNECTING,
    STAGE_FIREHOSE, STAGE_PARTITION_PREFIX, STAGE_PATCHING, STAGE_PROVISIONING, STAGE_RESETTING,
    STAGE_SAHARA, TAG_QDL_AUTOCONFIG_FAILED, TAG_QDL_CONNECTION_FAILED, TAG_QDL_ERROR,
    TAG_QDL_PERMISSION_DENIED, UFS_PARTITION_LABEL,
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
        if e.contains("NAKed") && device.rw.stop.check().is_ok() {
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
                    return Err(format!("Failed to write UFS image: {e} The UFS module is likely unprovisioned (no LUN 0); provision it before flashing."));
                }
                ProvisionSource::Unavailable(reason) => {
                    return Err(format!("Failed to write UFS image: {e} The module looks unprovisioned and auto-provisioning could not run: {reason}"));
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

/// Stream `image_path` to UFS LUN 0 sector 0. Returns the raw qdlrs error string on failure
/// so the caller can branch on a `<program>` NAK (unprovisioned module).
fn write_ufs_image(
    device: &mut Board,
    image_path: &Path,
    image_len: u64,
    state: &Arc<FlashState>,
) -> Result<(), String> {
    let file = fs::File::open(image_path).map_err(|e| format!("Failed to open image: {}", e))?;
    let progress_state = state.clone();
    let stop = device.rw.stop.clone();
    let mut reader = ImageReader::new(file, image_len, state.clone(), stop, move |sent| {
        progress_state.written_bytes.store(sent, Ordering::SeqCst);
    });
    let sectors = raw_num_sectors(image_len, device.fh_cfg.storage_sector_size);
    firehose_program_storage(device, &mut reader, "system", sectors, 0, 0, "0")
        .map_err(|e| format!("{e:#}"))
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

    // OEM key hash (best effort, result unused).
    let _ = sahara_run(
        &mut device,
        SaharaMode::Command,
        Some(qdl::sahara::SaharaCmdModeCmd::ReadOemKeyHash),
        &mut [],
        vec![],
        false,
    );

    log_info!("qdl::flash", "Uploading firehose programmer...");
    let elf_data =
        fs::read(elf_path).map_err(|e| format!("Failed to read firehose programmer: {}", e))?;
    sahara_run(
        &mut device,
        SaharaMode::WaitingForImage,
        None,
        &mut [Some(elf_data)],
        vec![],
        false,
    )
    .map_err(|e| {
        let on_the_link = e.chain().any(|cause| cause.is::<std::io::Error>());
        let tag = if on_the_link {
            TAG_QDL_CONNECTION_FAILED
        } else {
            TAG_QDL_ERROR
        };
        let hint = "The firehose programmer may be incompatible.";
        tagged(tag, format!("Sahara upload failed: {e:#}. {hint}"))
    })?;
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
        // The TAR writer always configures eMMC. XML may describe a different sector size, but never changes the write window.
        let window_bytes = sectors
            .checked_mul(sector_size)
            .ok_or_else(|| "TAR program sector count overflows its write window".to_string())?
            as u64;
        let offset_bytes = u64::from(offset.unwrap_or(0))
            .checked_mul(sector_size as u64)
            .ok_or_else(|| "TAR program file offset overflows".to_string())?;
        Ok(Self {
            sectors,
            window_bytes,
            offset_bytes,
            injectable: offset == Some(0)
                && declared_size == Some(sector_size)
                && flag_off("sparse")
                && flag_off("readbackverify")
                && flag_off("read_back_verify"),
        })
    }

    /// Bytes `path` has for this partition. With none, the whole partition would be written as zeros.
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
    pub fn read(flash_dir: &Path, extract_root: &Path) -> Result<Self, String> {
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
                        return Err(tagged(TAG_IMAGE_INVALID, reason));
                    }
                    Ok(meta) if geometry.sectors == 0 && meta.len() > 0 => {
                        let reason = format!("{filename} has data but no sector count");
                        return Err(tagged(TAG_IMAGE_INVALID, reason));
                    }
                    Ok(meta) if meta.len() > 0 => {
                        geometry.data_len(path)?;
                        total_bytes = total_bytes
                            .checked_add(geometry.window_bytes)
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
            entries,
            total_bytes,
        })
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
) -> Result<(), String> {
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
        log_info!(
            "qdl::flash",
            "Programming partition: {label} (file: {}, sectors: {})",
            path.display(),
            entry.geometry.sectors
        );
        let mut file =
            fs::File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
        if entry.geometry.offset_bytes > 0 {
            file.seek(SeekFrom::Start(entry.geometry.offset_bytes))
                .map_err(|e| format!("Failed to seek in {}: {e}", path.display()))?;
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
        firehose_program_storage(
            device,
            &mut reader,
            label,
            entry.geometry.sectors,
            entry.slot,
            entry.phys_part_idx,
            &entry.start_sector,
        )
        .map_err(|e| format!("Failed to program partition {label}: {e:#}"))?;
        bytes_written += entry.geometry.window_bytes;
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

/// Image source for the qdl crate, which unwraps a read error and reads each block once, ignoring the count.
struct ImageReader<R: Read, F: FnMut(u64)> {
    inner: R,
    /// Image bytes still to come. After them the rest of the partition is zeros.
    left: u64,
    bytes_transferred: u64,
    on_progress: F,
    state: Arc<FlashState>,
    stop: StopReason,
}

impl<R: Read, F: FnMut(u64)> ImageReader<R, F> {
    fn new(inner: R, len: u64, state: Arc<FlashState>, stop: StopReason, on_progress: F) -> Self {
        Self {
            inner,
            left: len,
            bytes_transferred: 0,
            on_progress,
            state,
            stop,
        }
    }
}

impl<R: Read, F: FnMut(u64)> Read for ImageReader<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.state.is_cancelled.load(Ordering::SeqCst) {
            self.stop.set(QDL_CANCELLED_ERROR);
            return Ok(0);
        }
        let wanted = buf.len().min(self.left.try_into().unwrap_or(usize::MAX));
        let mut filled = 0;
        while filled < wanted {
            let problem = match self.inner.read(&mut buf[filled..wanted]) {
                Ok(0) => "it became shorter during the flash".to_string(),
                Ok(n) => {
                    filled += n;
                    continue;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => e.to_string(),
            };
            let reason = format!("Could not read the image: {problem}");
            self.stop.set(tagged(TAG_QDL_ERROR, reason));
            return Ok(0);
        }
        self.left -= filled as u64;
        self.bytes_transferred += buf.len() as u64;
        (self.on_progress)(self.bytes_transferred);
        Ok(filled)
    }
}

#[cfg(test)]
mod board_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const ROOTFS_WINDOW_SECTORS: u64 = 20_920_568;

    struct Layout {
        dir: PathBuf,
        root: PathBuf,
        flash_dir: PathBuf,
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    // The real Arduino UNO Q rawprogram0.xml shape, with `filename` for the rootfs entry.
    fn arduino_layout(tag: &str, rootfs_filename: &str) -> Layout {
        let dir = crate::utils::test_scratch_dir(tag);
        let root = super::super::extract::extraction_dir(&dir);
        let flash_dir = root.join("arduino-images").join("flash");
        fs::create_dir_all(&flash_dir).unwrap();
        let rootfs = vec![0u8; 4096];
        fs::write(
            root.join("arduino-images").join("disk-sdcard.img.root"),
            rootfs,
        )
        .unwrap();
        fs::write(
            flash_dir.join(RAWPROGRAM_XML),
            format!(
                r#"<?xml version="1.0" ?><data><program SECTOR_SIZE_IN_BYTES="512" file_sector_offset="0" filename="{rootfs_filename}" label="rootfs" num_partition_sectors="{ROOTFS_WINDOW_SECTORS}" physical_partition_number="0" readbackverify="false" sparse="false" start_sector="1050624"/></data>"#
            ),
        )
        .unwrap();
        Layout {
            dir,
            root,
            flash_dir,
        }
    }

    #[test]
    fn the_arduino_rootfs_resolves_inside_the_extraction() {
        let layout = arduino_layout("ok", "../disk-sdcard.img.root");
        let program = TarProgram::read(&layout.flash_dir, &layout.root).unwrap();
        let entry = &program.entries[0];
        assert!(entry
            .file
            .as_ref()
            .unwrap()
            .starts_with(layout.root.canonicalize().unwrap()));
        assert_eq!(
            entry.geometry.window_bytes,
            ROOTFS_WINDOW_SECTORS * QdlStorage::Emmc.sector_size() as u64
        );
        assert!(entry.geometry.injectable);
        let refusal = program.injectable_rootfs().err().unwrap();
        assert!(refusal.contains("ext4"), "{refusal}");
    }

    #[test]
    fn a_rootfs_missing_or_outside_the_extraction_is_an_error_not_a_skip() {
        for name in ["../../../user.img", "/etc/hosts", "../absent.root"] {
            let layout = arduino_layout("escape", name);
            assert!(
                TarProgram::read(&layout.flash_dir, &layout.root).is_err(),
                "{name}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_rootfs_is_never_injected() {
        let layout = arduino_layout("symlink", "rootfs.link");
        let real = layout
            .root
            .join("arduino-images")
            .join("disk-sdcard.img.root");
        std::os::unix::fs::symlink(&real, layout.flash_dir.join("rootfs.link")).unwrap();
        assert!(TarProgram::read(&layout.flash_dir, &layout.root)
            .unwrap()
            .injectable_rootfs()
            .is_err());

        let layout = arduino_layout("hardlink", "../disk-sdcard.img.root");
        let real = layout
            .root
            .join("arduino-images")
            .join("disk-sdcard.img.root");
        fs::hard_link(&real, layout.root.join("second-name")).unwrap();
        assert!(TarProgram::read(&layout.flash_dir, &layout.root)
            .unwrap()
            .injectable_rootfs()
            .is_err());
    }

    #[test]
    fn tar_layout_uses_actual_emmc_sectors_and_checked_offsets() {
        let mut attrs = IndexMap::new();
        let sector = QdlStorage::Emmc.sector_size();
        attrs.insert("num_partition_sectors".to_string(), "8".to_string());
        attrs.insert("SECTOR_SIZE_IN_BYTES".to_string(), "4096".to_string());
        let geometry = ProgramGeometry::parse(&attrs, sector).unwrap();
        assert_eq!(geometry.window_bytes, 8 * sector as u64);
        assert!(!geometry.injectable);
        attrs.shift_remove("SECTOR_SIZE_IN_BYTES");
        attrs.insert("file_sector_offset".to_string(), u32::MAX.to_string());
        let geometry = ProgramGeometry::parse(&attrs, sector).unwrap();
        assert_eq!(geometry.offset_bytes, u64::from(u32::MAX) * sector as u64);
        assert!(!geometry.injectable);
        attrs.insert(
            "file_sector_offset".to_string(),
            (u64::from(u32::MAX) + 1).to_string(),
        );
        let geometry = ProgramGeometry::parse(&attrs, sector).unwrap();
        assert_eq!(
            geometry.offset_bytes, 0,
            "the writer retains its legacy zero offset"
        );
        assert!(
            !geometry.injectable,
            "an invalid offset cannot authorize injection"
        );
        attrs.insert("num_partition_sectors".to_string(), usize::MAX.to_string());
        assert!(ProgramGeometry::parse(&attrs, sector).is_err());
    }

    #[test]
    fn every_program_file_must_stay_inside_the_extraction() {
        let layout = arduino_layout("program", "../disk-sdcard.img.root");
        let attrs = |filename: &str| {
            let mut attrs = IndexMap::new();
            attrs.insert("filename".to_string(), filename.to_string());
            attrs
        };
        assert!(program_file(
            &layout.root,
            &layout.flash_dir,
            &attrs("../disk-sdcard.img.root")
        )
        .unwrap()
        .is_some());
        assert!(program_file(&layout.root, &layout.flash_dir, &attrs(""))
            .unwrap()
            .is_none());
        assert!(program_file(&layout.root, &layout.flash_dir, &attrs("../../../etc.img")).is_err());
    }

    #[test]
    fn an_empty_ufs_image_is_refused_before_connecting() {
        let tmp = tempfile::tempdir().unwrap();
        let image = tmp.path().join("empty-ufs.img");
        fs::write(&image, b"").unwrap();
        let state = Arc::new(FlashState::new());

        let err = qdl_flash_ufs(
            &image,
            &tmp.path().join("missing-loader.elf"),
            "qdl://missing",
            ProvisionSource::Absent,
            state.clone(),
        )
        .unwrap_err();

        assert!(err.starts_with(crate::utils::TAG_IMAGE_INVALID), "{err}");
        assert!(!state.qdl.is_active.load(Ordering::SeqCst));
    }

    #[test]
    fn ufs_provisioning_packets_keep_document_attribute_order() {
        let tmp = tempfile::tempdir().unwrap();
        let xml = tmp.path().join("provision.xml");
        fs::write(
            &xml,
            r#"<?xml version="1.0" ?>
<data>
  <ufs bNumberLU="1" bBootEnable="1" bDescrAccessEn="0" LUNum="0" bLUEnable="1" commit="false"/>
  <ufs LUNum="0" bLUEnable="1" size_in_kb="0" commit="true"/>
</data>"#,
        )
        .unwrap();

        let commands = super::super::provision::parse_ufs_commands(&xml).unwrap();
        let keys: Vec<&str> = commands[0].iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "bNumberLU",
                "bBootEnable",
                "bDescrAccessEn",
                "LUNum",
                "bLUEnable",
                "commit"
            ]
        );
        assert_eq!(
            String::from_utf8(build_ufs_packet(&commands[1])).unwrap(),
            "<?xml version=\"1.0\" ?>\n<data>\n  <ufs LUNum=\"0\" bLUEnable=\"1\" size_in_kb=\"0\" commit=\"true\" />\n</data>"
        );
    }

    #[test]
    fn raw_num_sectors_rounds_up() {
        assert_eq!(raw_num_sectors(0, 4096), 0);
        assert_eq!(raw_num_sectors(4096, 4096), 1);
        assert_eq!(raw_num_sectors(4097, 4096), 2);
        assert_eq!(raw_num_sectors(8192, 4096), 2);
        assert_eq!(raw_num_sectors(512, 512), 1);
    }
}
