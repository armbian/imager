// SPDX-License-Identifier: BSD-3-Clause
// Copyright (c) Qualcomm Technologies, Inc. and/or its subsidiaries.

use anyhow::{Result, bail};
use indexmap::IndexMap;

use crate::{
    AckMode, FirehoseStatus, NakStage, QdlChan, firehose_configure, read_reply, validate_chunk,
};

const FH_PROTO_VERSION_SUPPORTED: u32 = 1;
const PAYLOAD_SIZE: &str = "MaxPayloadSizeToTargetInBytes";
const PAYLOAD_LIMIT: &str = "MaxPayloadSizeToTargetInBytesSupported";
const MIN_PROTOCOL: &str = "MinVersionSupported";
const PROTOCOL_VERSION: &str = "Version";
const XML_SIZE: &str = "MaxXMLSizeInBytes";

pub fn firehose_parser_ack_nak<T: QdlChan>(
    _: &mut T,
    attrs: &IndexMap<String, String>,
) -> Result<FirehoseStatus> {
    match attrs.get("value").map(String::as_str) {
        Some("ACK") => Ok(FirehoseStatus::Ack),
        Some("NAK") => Ok(FirehoseStatus::Nak),
        _ => bail!("Malformed Firehose ACK/NAK"),
    }
}

fn parse_nonzero(attrs: &IndexMap<String, String>, key: &str) -> Result<Option<usize>> {
    attrs
        .get(key)
        .map(|value| {
            value
                .parse::<usize>()
                .ok()
                .filter(|&size| size != 0)
                .ok_or_else(|| anyhow::anyhow!("Invalid Firehose {key}"))
        })
        .transpose()
}

fn negotiated_size(attrs: &IndexMap<String, String>, key: &str) -> Result<usize> {
    parse_nonzero(attrs, key)?
        .ok_or_else(|| anyhow::anyhow!("Firehose configure ACK did not report {key}"))
}

pub fn firehose_negotiate(channel: &mut impl QdlChan) -> Result<()> {
    let sector = channel.fh_config().storage_sector_size;
    let mut retried = false;
    loop {
        firehose_configure(channel, false)?;
        let reply = read_reply(channel)?;
        let attrs = &reply.element.attributes;
        let requested = channel.fh_config().send_buffer_size;
        if reply.status == FirehoseStatus::Nak {
            if !retried
                && reply.raw_mode != Some(true)
                && let Some(size) = parse_nonzero(attrs, PAYLOAD_SIZE)?
                && size < requested
            {
                validate_chunk(sector, size)?;
                channel.mut_fh_config().send_buffer_size = size;
                retried = true;
                continue;
            }
            return reply.expect(NakStage::Command, AckMode::Xml);
        }
        let accepted = negotiated_size(attrs, PAYLOAD_SIZE)?;
        let limit = negotiated_size(attrs, PAYLOAD_LIMIT)?;
        let xml_size = negotiated_size(attrs, XML_SIZE)?;
        let min_version = negotiated_size(attrs, MIN_PROTOCOL)?;
        if attrs
            .get(PROTOCOL_VERSION)
            .is_none_or(|value| value.trim().is_empty())
        {
            bail!("Firehose configure ACK did not report its protocol version");
        }
        if min_version > FH_PROTO_VERSION_SUPPORTED as usize {
            bail!("Unsupported Firehose protocol version");
        }
        if accepted > limit {
            bail!("Firehose configure ACK reported inconsistent transfer sizes");
        }
        let chunk = accepted.min(requested);
        validate_chunk(sector, chunk)?;
        reply.expect(NakStage::Command, AckMode::Xml)?;
        channel.mut_fh_config().send_buffer_size = chunk;
        channel.mut_fh_config().xml_buf_size = xml_size;
        return Ok(());
    }
}
