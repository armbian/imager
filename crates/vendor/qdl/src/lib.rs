// SPDX-License-Identifier: BSD-3-Clause
// Copyright (c) Qualcomm Technologies, Inc. and/or its subsidiaries.
use anstream::println;
use anyhow::{Context, Result};
use indexmap::IndexMap;
use owo_colors::OwoColorize;
use parsers::firehose_parser_ack_nak;
use std::cmp::min;
use std::io::{self, Read, Write};
use std::str::{self, FromStr};
use types::FirehoseResetMode;
use types::FirehoseStatus;
use types::FirehoseStorageType;
use types::QdlBackend;
use types::QdlChan;
use types::QdlReadWrite;

use anyhow::bail;
use xmltree::{self, Element, XMLNode};

mod firehose_exchange;
use firehose_exchange::{AckMode, MAX_EMPTY_READS, drain_power_ack, read_reply};
pub use firehose_exchange::{
    FirehoseNak, NakStage, find_error, firehose_read_welcome, is_usb_disconnect,
};

pub mod parsers;
pub mod sahara;
pub mod types;
#[cfg(feature = "usb")]
pub mod usb;

pub fn setup_target_device(
    backend: QdlBackend,
    _serial_no: Option<String>,
    _port: Option<String>,
) -> Result<Box<dyn QdlReadWrite>> {
    match backend {
        #[cfg(feature = "usb")]
        QdlBackend::Usb => match usb::setup_usb_device(_serial_no) {
            Ok(d) => Ok(Box::new(d)),
            Err(e) => Err(e),
        },
        // If all back-ends are compiled in, this throws a warning
        #[allow(unreachable_patterns)]
        _ => bail!("The {:?} backend is not supported in this build", backend),
    }
}

/// Wrapper for easily creating Firehose-y XML packets
fn firehose_xml_setup(op: &str, kvps: &[(&str, &str)]) -> anyhow::Result<Vec<u8>> {
    let mut xml = Element::new("data");
    let mut op_node = Element::new(op);
    for kvp in kvps.iter() {
        op_node
            .attributes
            .insert(kvp.0.to_owned(), kvp.1.to_owned());
    }

    xml.children.push(XMLNode::Element(op_node));

    // TODO: define a more verbose level
    // println!("SEND: {}", format!("{:?}", xml).bright_cyan());

    let mut buf = Vec::<u8>::new();
    xml.write(&mut buf)?;

    Ok(buf)
}

pub(crate) const USB_TRANSFER_BYTES: usize = 1024 * 1024;
const XML_PADDING_BOUNDARY: usize = 512;

pub fn firehose_read<T: QdlChan>(
    channel: &mut T,
    response_parser: fn(&mut T, &IndexMap<String, String>) -> Result<FirehoseStatus>,
) -> Result<FirehoseStatus> {
    let reply = read_reply(channel)?;
    response_parser(channel, &reply.element.attributes)
}

fn write_packet(channel: &mut impl Write, buf: &[u8]) -> io::Result<()> {
    if channel.write(buf)? != buf.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "Short Firehose transfer",
        ));
    }
    channel.flush()
}

fn read_chunk(input: &mut impl Read, mut chunk: &mut [u8]) -> io::Result<()> {
    while !chunk.is_empty() {
        let n = input.read(chunk)?;
        if n == 0 || n > chunk.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Short Firehose input",
            ));
        }
        chunk = &mut chunk[n..];
    }
    Ok(())
}

/// Send a Firehose packet
pub fn firehose_write<T: QdlChan>(channel: &mut T, buf: &mut [u8]) -> Result<()> {
    let mut packet = buf.to_vec();
    if !packet.is_empty() && packet.len().is_multiple_of(XML_PADDING_BOUNDARY) {
        packet.push(b'\n');
    }
    write_packet(channel, &packet).context("Error sending Firehose command")
}

/// Send a Firehose packet and require an ACK; never reset as a side effect.
pub fn firehose_write_getack<T: QdlChan>(
    channel: &mut T,
    buf: &mut [u8],
    operation: String,
) -> Result<()> {
    firehose_write(channel, buf)?;
    read_reply(channel)?
        .expect(NakStage::Command, AckMode::Xml)
        .with_context(|| format!("Could not {operation}"))
}

fn validate_chunk(sector_size: usize, chunk_size: usize) -> Result<()> {
    if sector_size == 0
        || chunk_size < sector_size
        || chunk_size > USB_TRANSFER_BYTES
        || !chunk_size.is_multiple_of(sector_size)
    {
        bail!(
            "Unsupported Firehose transfer size ({chunk_size} bytes for {sector_size}-byte sectors)"
        );
    }
    Ok(())
}

/// Test performance without sample data
pub fn firehose_benchmark<T: QdlChan>(
    channel: &mut T,
    trials: u32,
    test_write_perf: bool,
) -> anyhow::Result<()> {
    let mut xml = firehose_xml_setup(
        "benchmark",
        &[
            ("trials", &trials.to_string()),
            (
                "TestWritePerformance",
                &(test_write_perf as u32).to_string(),
            ),
            (
                "TestReadPerformance",
                &(!test_write_perf as u32).to_string(),
            ),
        ],
    )?;

    firehose_write_getack(channel, &mut xml, "issue a NOP".to_owned())
}

/// Send a "Hello"-type packet to the Device
pub fn firehose_configure<T: QdlChan>(
    channel: &mut T,
    skip_storage_init: bool,
) -> anyhow::Result<()> {
    let config = channel.fh_config();
    validate_chunk(config.storage_sector_size, config.send_buffer_size)?;
    let mut xml = firehose_xml_setup(
        "configure",
        &[
            ("AckRawDataEveryNumPackets", "0"), // TODO: (low prio)
            (
                "SkipWrite",
                &(channel.fh_config().bypass_storage as u32).to_string(),
            ),
            ("SkipStorageInit", &(skip_storage_init as u32).to_string()),
            ("MemoryName", &config.storage_type.to_string()),
            ("AlwaysValidate", &(config.hash_packets as u32).to_string()),
            ("Verbose", &(config.verbose_firehose as u32).to_string()),
            ("MaxDigestTableSizeInBytes", "8192"), // TODO: (low prio)
            (
                "MaxPayloadSizeToTargetInBytes",
                &config.send_buffer_size.to_string(),
            ),
            // Zero-length-packet aware host
            ("ZLPAwareHost", "1"),
        ],
    )?;

    firehose_write(channel, &mut xml)
}

/// Do nothing, hopefully succesfully
pub fn firehose_nop<T: QdlChan>(channel: &mut T) -> anyhow::Result<()> {
    let mut xml = firehose_xml_setup("nop", &[("value", "ping")])?;

    firehose_write_getack(channel, &mut xml, "issue a NOP".to_owned())
}

/// Get information about the physical partition of a storage medium (e.g. LUN)
/// Prints to \<log\> only
pub fn firehose_get_storage_info<T: QdlChan>(
    channel: &mut T,
    phys_part_idx: u8,
) -> anyhow::Result<()> {
    let mut xml = firehose_xml_setup(
        "getstorageinfo",
        &[("physical_partition_number", &phys_part_idx.to_string())],
    )?;

    firehose_write(channel, &mut xml)?;

    firehose_read::<T>(channel, firehose_parser_ack_nak).and(Ok(()))
}

/// Alter Device (TODO: or Host) storage
pub fn firehose_patch<T: QdlChan>(
    channel: &mut T,
    byte_off: u64,
    slot: u8,
    phys_part_idx: u8,
    size: u64,
    start_sector: &str,
    val: &str,
) -> anyhow::Result<()> {
    let mut xml: Vec<u8> = firehose_xml_setup(
        "patch",
        &[
            (
                "SECTOR_SIZE_IN_BYTES",
                &channel.fh_config().storage_sector_size.to_string(),
            ),
            ("byte_offset", &byte_off.to_string()),
            ("filename", "DISK"), // DISK means "patch device's storage"
            ("slot", &slot.to_string()),
            ("physical_partition_number", &phys_part_idx.to_string()),
            ("size_in_bytes", &size.to_string()),
            ("start_sector", start_sector),
            ("value", val),
        ],
    )?;

    firehose_write_getack(channel, &mut xml, "patch".to_string())
}

/// Peek at memory
/// Prints to \<log\> only
pub fn firehose_peek<T: QdlChan>(
    channel: &mut T,
    addr: u64,
    byte_count: u64,
) -> anyhow::Result<()> {
    if channel.fh_config().skip_firehose_log {
        println!(
            "{}",
            "Warning: firehose <peek> only prints to <log>, remove --skip-firehose-log"
                .bright_red()
        );
    }

    let mut xml: Vec<u8> = firehose_xml_setup(
        "peek",
        &[
            ("address64", &addr.to_string()),
            ("size_in_bytes", &byte_count.to_string()),
        ],
    )?;

    firehose_write_getack(channel, &mut xml, format!("peek @ {addr:#x}"))
}

/// Poke at memory
/// This can lead to lock-ups and resets
// TODO:x
pub fn firehose_poke<T: QdlChan>(
    channel: &mut T,
    addr: u64,
    // TODO: byte count is 1..=8
    byte_count: u8,
    val: u64,
) -> anyhow::Result<()> {
    let mut xml: Vec<u8> = firehose_xml_setup(
        "poke",
        &[
            ("address64", &addr.to_string()),
            ("size_in_bytes", &byte_count.to_string()),
            ("value", &val.to_string()),
        ],
    )?;

    firehose_write_getack(channel, &mut xml, format!("peek @ {addr:#x}"))
}

/// Write to Device storage
pub fn firehose_program_storage<T: QdlChan>(
    channel: &mut T,
    data: &mut impl Read,
    label: &str,
    num_sectors: usize,
    slot: u8,
    phys_part_idx: u8,
    start_sector: &str,
) -> anyhow::Result<()> {
    let config = *channel.fh_config();
    validate_chunk(config.storage_sector_size, config.send_buffer_size)?;
    let mut bytes_left = num_sectors
        .checked_mul(config.storage_sector_size)
        .filter(|bytes| *bytes != 0)
        .ok_or_else(|| anyhow::anyhow!("Invalid Firehose program length"))?;
    let mut xml = firehose_xml_setup(
        "program",
        &[
            (
                "SECTOR_SIZE_IN_BYTES",
                &channel.fh_config().storage_sector_size.to_string(),
            ),
            ("num_partition_sectors", &num_sectors.to_string()),
            ("slot", &slot.to_string()),
            ("physical_partition_number", &phys_part_idx.to_string()),
            ("start_sector", start_sector),
            (
                "read_back_verify",
                &(channel.fh_config().read_back_verify as u32).to_string(),
            ),
        ],
    )?;

    firehose_write(channel, &mut xml)?;

    read_reply(channel)?.expect(NakStage::Program, AckMode::StartRaw)?;

    let mut buf = vec![0; config.send_buffer_size.min(bytes_left)];
    while bytes_left > 0 {
        let len = bytes_left.min(buf.len());
        let chunk = &mut buf[..len];
        read_chunk(data, chunk)
            .with_context(|| format!("Error reading data for partition {label}"))?;
        write_packet(channel, chunk)
            .with_context(|| format!("Error sending data for partition {label}"))?;
        bytes_left -= len;
    }

    if config.backend == QdlBackend::Usb {
        write_packet(channel, &[]).context("Error sending ZLP")?;
    }

    read_reply(channel)?.expect(NakStage::EndOfWrite, AckMode::FinishedRaw)
}

/// Get a SHA256 digest of a portion of Device storage
pub fn firehose_checksum_storage<T: QdlChan>(
    channel: &mut T,
    num_sectors: usize,
    phys_part_idx: u8,
    start_sector: u32,
) -> anyhow::Result<()> {
    let mut xml = firehose_xml_setup(
        "getsha256digest",
        &[
            (
                "SECTOR_SIZE_IN_BYTES",
                &channel.fh_config().storage_sector_size.to_string(),
            ),
            ("num_partition_sectors", &num_sectors.to_string()),
            ("physical_partition_number", &phys_part_idx.to_string()),
            ("start_sector", &start_sector.to_string()),
        ],
    )?;

    firehose_write(channel, &mut xml)?;

    // TODO: figure out some sane way to figure out the timeout
    if firehose_read::<T>(channel, firehose_parser_ack_nak)? != FirehoseStatus::Ack {
        bail!("Checksum request was NAKed");
    }

    Ok(())
}

/// Read (sector-aligned) parts of storage.
pub fn firehose_read_storage(
    channel: &mut impl QdlChan,
    out: &mut impl Write,
    num_sectors: usize,
    slot: u8,
    phys_part_idx: u8,
    start_sector: u32,
) -> anyhow::Result<()> {
    let config = *channel.fh_config();
    let mut bytes_left = num_sectors
        .checked_mul(config.storage_sector_size)
        .filter(|bytes| {
            *bytes != 0
                && config.recv_buffer_size != 0
                && config.recv_buffer_size <= USB_TRANSFER_BYTES
        })
        .ok_or_else(|| anyhow::anyhow!("Invalid Firehose read length"))?;
    let mut xml = firehose_xml_setup(
        "read",
        &[
            (
                "SECTOR_SIZE_IN_BYTES",
                &channel.fh_config().storage_sector_size.to_string(),
            ),
            ("num_partition_sectors", &num_sectors.to_string()),
            ("slot", &slot.to_string()),
            ("physical_partition_number", &phys_part_idx.to_string()),
            ("start_sector", &start_sector.to_string()),
        ],
    )?;

    firehose_write(channel, &mut xml)?;
    read_reply(channel)?.expect(NakStage::Command, AckMode::StartRaw)?;
    let mut buf = vec![0; config.recv_buffer_size.min(bytes_left)];
    let mut empty_reads = 0;
    while bytes_left > 0 {
        let len = min(bytes_left, buf.len());
        let n = channel
            .read(&mut buf[..len])
            .context("Error receiving Firehose data")?;
        if n == 0 {
            empty_reads += 1;
            if empty_reads == MAX_EMPTY_READS {
                bail!("No Firehose data received");
            }
            continue;
        }
        if n > len {
            bail!("Invalid Firehose read length");
        }
        empty_reads = 0;
        out.write_all(&buf[..n])?;
        bytes_left -= n;
    }
    read_reply(channel)?.expect(NakStage::Command, AckMode::FinishedRaw)
}

/// Reboot or power off the Device
pub fn firehose_reset<T: QdlChan>(
    channel: &mut T,
    mode: &FirehoseResetMode,
    delay_in_sec: u32,
) -> anyhow::Result<()> {
    let mut xml = firehose_xml_setup(
        "power",
        &[
            (
                "value",
                match mode {
                    FirehoseResetMode::ResetToEdl => "reset_to_edl",
                    FirehoseResetMode::Reset => "reset",
                    FirehoseResetMode::Off => "off",
                },
            ),
            ("DelayInSeconds", &delay_in_sec.to_string()),
        ],
    )?;

    firehose_write(channel, &mut xml)?;
    match read_reply(channel) {
        Ok(reply) => reply.expect(NakStage::Command, AckMode::Xml)?,
        Err(e) if is_usb_disconnect(e.as_ref()) => return Ok(()),
        Err(e) => return Err(e),
    }
    drain_power_ack(channel);
    Ok(())
}

/// Mark a physical storage partition as bootable
pub fn firehose_set_bootable<T: QdlChan>(channel: &mut T, drive_idx: u8) -> anyhow::Result<()> {
    let mut xml = firehose_xml_setup(
        "setbootablestoragedrive",
        &[("value", &drive_idx.to_string())],
    )?;

    firehose_write_getack(
        channel,
        &mut xml,
        format!("set partition {drive_idx} as bootable"),
    )
}

pub fn firehose_get_default_sector_size(t: &str) -> Option<usize> {
    match FirehoseStorageType::from_str(t).ok()? {
        FirehoseStorageType::Emmc => Some(512),
        FirehoseStorageType::Nand => Some(4096),
        FirehoseStorageType::Nvme => Some(512),
        FirehoseStorageType::Ufs => Some(4096),
        FirehoseStorageType::Spinor => Some(4096),
    }
}
