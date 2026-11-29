// SPDX-License-Identifier: BSD-3-Clause
// Copyright (c) Qualcomm Technologies, Inc. and/or its subsidiaries.
use anyhow::{Context, Result, bail};
use nusb::{
    DeviceInfo, Endpoint, MaybeFuture,
    transfer::{Buffer, Bulk, In, Out},
};
use std::{
    io::{self, BufRead, Read, Write},
    time::Duration,
};

use crate::{USB_TRANSFER_BYTES, types::QdlReadWrite};

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(10);
const USB_VID_QCOM: u16 = 0x05c6;
const USB_PID_EDL: [u16; 2] = [0x9008, 0x900e];
const INTF_DESC_PROTO_CODES: [u8; 3] = [0x10, 0x11, 0xFF];
const INTF_VENDOR_SPECIFIC: u8 = 0xFF;
const PRODUCT_SN_MARKER: &str = "_SN:";

pub struct QdlUsbConfig {
    _device: nusb::Device,
    reader: Endpoint<Bulk, In>,
    writer: Endpoint<Bulk, Out>,
    input: Option<Buffer>,
    output: Option<Buffer>,
    pos: usize,
    read_timeout: Duration,
}

impl QdlUsbConfig {
    fn write_transfer(&mut self, buffer: Buffer, expected: usize) -> io::Result<Buffer> {
        if self.writer.pending() != 0 {
            return Err(io::Error::other("A previous USB write did not complete"));
        }
        self.writer.submit(buffer);
        let Some(completion) = self.writer.wait_next_complete(TRANSFER_TIMEOUT) else {
            self.writer.cancel_all();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "USB write timed out",
            ));
        };
        completion.status?;
        if completion.actual_len != expected {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "Short USB write"));
        }
        Ok(completion.buffer)
    }
}

impl Write for QdlUsbConfig {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            self.write_transfer(Buffer::new(0), 0)?;
            return Ok(0);
        }
        let len = buf.len().min(USB_TRANSFER_BYTES);
        let mut buffer = self
            .output
            .take()
            .unwrap_or_else(|| self.writer.allocate(USB_TRANSFER_BYTES));
        buffer.clear();
        buffer.extend_from_slice(&buf[..len]);
        self.output = Some(self.write_transfer(buffer, len)?);
        if len.is_multiple_of(self.writer.max_packet_size()) {
            self.write_transfer(Buffer::new(0), 0)?;
        }
        Ok(len)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for QdlUsbConfig {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let input = self.fill_buf()?;
        let len = input.len().min(out.len());
        out[..len].copy_from_slice(&input[..len]);
        self.consume(len);
        Ok(len)
    }
}

impl BufRead for QdlUsbConfig {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self
            .input
            .as_ref()
            .is_none_or(|buffer| self.pos == buffer.len())
        {
            if self.reader.pending() == 0 {
                let mut buffer = self
                    .input
                    .take()
                    .unwrap_or_else(|| self.reader.allocate(USB_TRANSFER_BYTES));
                buffer.set_requested_len(USB_TRANSFER_BYTES);
                self.reader.submit(buffer);
            }
            let completion = self
                .reader
                .wait_next_complete(self.read_timeout)
                .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "USB read timed out"))?;
            completion.status?;
            self.input = Some(completion.buffer);
            self.pos = 0;
        }
        Ok(self
            .input
            .as_ref()
            .and_then(|buffer| buffer.get(self.pos..))
            .unwrap_or_default())
    }

    fn consume(&mut self, amt: usize) {
        let len = self.input.as_ref().map_or(0, |buffer| buffer.len());
        self.pos = self.pos.saturating_add(amt).min(len);
    }
}

impl QdlReadWrite for QdlUsbConfig {
    fn set_read_timeout(&mut self, timeout: Duration) {
        self.read_timeout = timeout.min(TRANSFER_TIMEOUT);
    }
}

fn edl(info: &DeviceInfo) -> bool {
    info.vendor_id() == USB_VID_QCOM && USB_PID_EDL.contains(&info.product_id())
}

pub fn setup_usb_device(serial_no: Option<String>) -> Result<QdlUsbConfig> {
    let mut devices = nusb::list_devices().wait()?.filter(edl).filter(|info| {
        serial_no.as_ref().is_none_or(|serial| {
            info.product_string()
                .and_then(|product| product.split_once(PRODUCT_SN_MARKER))
                .is_some_and(|(_, sn)| sn.eq_ignore_ascii_case(serial))
        })
    });
    let info = devices.next().context("No matching EDL device")?;
    if devices.next().is_some() {
        bail!("Multiple matching EDL devices");
    }
    setup_usb_device_info(&info)
}

pub fn setup_usb_device_info(info: &DeviceInfo) -> Result<QdlUsbConfig> {
    if !edl(info) {
        bail!("Selected USB device is not in Qualcomm EDL mode");
    }
    let device = info.open().wait()?;
    let configuration = device.active_configuration()?;
    let interface = configuration
        .interface_alt_settings()
        .find(|d| {
            d.class() == INTF_VENDOR_SPECIFIC
                && d.subclass() == INTF_VENDOR_SPECIFIC
                && INTF_DESC_PROTO_CODES.contains(&d.protocol())
                && d.num_endpoints() >= 2
        })
        .context("No EDL interface")?;
    let endpoint = |direction| {
        interface
            .endpoints()
            .find(|e| {
                e.direction() == direction
                    && e.transfer_type() == nusb::descriptors::TransferType::Bulk
            })
            .map(|e| e.address())
            .context("Missing EDL bulk endpoint")
    };
    let in_addr = endpoint(nusb::transfer::Direction::In)?;
    let out_addr = endpoint(nusb::transfer::Direction::Out)?;
    let claimed = device
        .detach_and_claim_interface(interface.interface_number())
        .wait()
        .with_context(|| format!("Could not claim interface {}", interface.interface_number()))?;
    let reader = claimed.endpoint(in_addr)?;
    let writer = claimed.endpoint(out_addr)?;
    if reader.max_packet_size() == 0
        || writer.max_packet_size() == 0
        || !USB_TRANSFER_BYTES.is_multiple_of(reader.max_packet_size())
    {
        bail!("Unsupported EDL USB packet sizes");
    }
    Ok(QdlUsbConfig {
        _device: device,
        reader,
        writer,
        input: None,
        output: None,
        pos: 0,
        read_timeout: TRANSFER_TIMEOUT,
    })
}
