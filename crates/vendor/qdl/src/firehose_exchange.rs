// SPDX-License-Identifier: BSD-3-Clause

use std::error::Error;
use std::fmt;
use std::io;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use xmltree::{Element, XMLNode};

use crate::types::{FirehoseStatus, QdlChan};

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);
const POWER_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REPLY_PACKETS: usize = 256;
const MAX_XML_BYTES: usize = 64 * 1024;
const MAX_XML_TAGS: usize = 64;
pub(crate) const MAX_EMPTY_READS: usize = 4;
const XML_END: &[u8] = b"</data>";
const END_OF_WELCOME_LOG: &str = "INFO: End of supported functions";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NakStage {
    Command,
    Program,
    EndOfWrite,
}

#[derive(Debug)]
pub struct FirehoseNak {
    pub stage: NakStage,
    pub idle: bool,
}

impl fmt::Display for FirehoseNak {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.stage {
            NakStage::Command => "Firehose command was rejected (NAK)",
            NakStage::Program => "Firehose rejected the program request (NAK)",
            NakStage::EndOfWrite => "Firehose rejected the completed data stream (NAK)",
        })
    }
}

impl Error for FirehoseNak {}

pub(crate) struct Reply {
    pub element: Element,
    pub status: FirehoseStatus,
    pub raw_mode: Option<bool>,
}

#[derive(Clone, Copy)]
pub(crate) enum AckMode {
    Xml,
    StartRaw,
    FinishedRaw,
}

impl Reply {
    pub fn expect(self, stage: NakStage, mode: AckMode) -> Result<()> {
        if self.status == FirehoseStatus::Nak {
            return Err(FirehoseNak {
                stage,
                idle: self.raw_mode == Some(false),
            }
            .into());
        }
        match (mode, self.raw_mode) {
            (AckMode::Xml, None | Some(false))
            | (AckMode::StartRaw, Some(true))
            | (AckMode::FinishedRaw, Some(false)) => {}
            (AckMode::StartRaw, None) => bail!("Firehose did not confirm entry into raw mode"),
            (AckMode::FinishedRaw, None) => bail!("Firehose did not confirm the end of raw mode"),
            _ => bail!("Unexpected Firehose raw mode"),
        }
        Ok(())
    }
}

pub(crate) fn read_reply(channel: &mut impl QdlChan) -> Result<Reply> {
    match read_response(channel, false)? {
        Some(reply) => Ok(reply),
        None => bail!("Missing Firehose response"),
    }
}

pub fn firehose_read_welcome(channel: &mut impl QdlChan) -> Result<()> {
    if let Some(reply) = read_response(channel, true)? {
        reply.expect(NakStage::Command, AckMode::Xml)?;
    }
    Ok(())
}

fn read_response(channel: &mut impl QdlChan, welcome: bool) -> Result<Option<Reply>> {
    let deadline = Instant::now() + RESPONSE_TIMEOUT;
    let mut pending = Vec::new();
    let mut saw_log = false;
    let mut empty_reads = 0;
    let mut packets = 0;
    while packets < MAX_REPLY_PACKETS {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Firehose reply deadline exceeded",
            )
            .into());
        }
        channel.set_read_timeout(remaining);
        let available = match channel.fill_buf() {
            Err(e)
                if welcome
                    && saw_log
                    && pending.is_empty()
                    && e.kind() == io::ErrorKind::TimedOut =>
            {
                return Ok(None);
            }
            result => result.context("Error receiving Firehose response")?,
        };
        if available.is_empty() {
            empty_reads += 1;
            if empty_reads == MAX_EMPTY_READS {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "No Firehose response data",
                )
                .into());
            }
            continue;
        }
        empty_reads = 0;
        let previous = pending.len();
        let consumed = available.len().min(MAX_XML_BYTES - previous);
        pending.extend_from_slice(&available[..consumed]);
        let search = previous.saturating_sub(XML_END.len() - 1);
        let Some(end) = pending[search..]
            .windows(XML_END.len())
            .position(|w| w == XML_END)
        else {
            channel.consume(consumed);
            if pending.len() == MAX_XML_BYTES {
                bail!("Firehose response exceeds the XML size limit");
            }
            continue;
        };
        let end = search + end + XML_END.len();
        channel.consume(end - previous);
        let bytes = &pending[..end];
        if bytes
            .iter()
            .filter(|&&b| b == b'<')
            .take(MAX_XML_TAGS + 1)
            .count()
            > MAX_XML_TAGS
        {
            bail!("Firehose response has too many XML tags");
        }
        let xml = Element::parse(bytes).map_err(|_| anyhow::anyhow!("Malformed Firehose XML"))?;
        if xml.name != "data" {
            bail!("Firehose packet is missing its data element");
        }
        pending.clear();
        packets += 1;
        let envelope = Envelope::parse(xml)?;
        match envelope.response {
            Some(response) => {
                if let Some(reply) = parse_reply(response)? {
                    return Ok(Some(reply));
                }
                saw_log = false;
            }
            None => {
                saw_log |= envelope.saw_log;
                if welcome && envelope.end_of_welcome {
                    return Ok(None);
                }
            }
        }
    }
    bail!("Firehose reply exceeded the packet limit")
}

#[derive(Default)]
struct Envelope {
    response: Option<Element>,
    saw_log: bool,
    end_of_welcome: bool,
}

impl Envelope {
    fn parse(xml: Element) -> Result<Self> {
        let mut packet = Self::default();
        for node in xml.children {
            match node {
                XMLNode::Element(element) => {
                    if element.children.iter().any(|child| !ignorable(child)) {
                        bail!("Unexpected nested Firehose response data");
                    }
                    match element.name.as_str() {
                        "log" => {
                            packet.saw_log = true;
                            packet.end_of_welcome |= element
                                .attributes
                                .get("value")
                                .is_some_and(|value| value.starts_with(END_OF_WELCOME_LOG));
                        }
                        "response" if packet.response.is_none() => packet.response = Some(element),
                        "response" => bail!("Multiple Firehose responses in one packet"),
                        _ => bail!("Unexpected Firehose response element"),
                    }
                }
                other if ignorable(&other) => {}
                _ => bail!("Unexpected Firehose response data"),
            }
        }
        Ok(packet)
    }
}

fn ignorable(node: &XMLNode) -> bool {
    match node {
        XMLNode::Text(text) => text.trim().is_empty(),
        XMLNode::Comment(_) | XMLNode::ProcessingInstruction(..) => true,
        _ => false,
    }
}

fn parse_flag(value: Option<&str>) -> Result<Option<bool>> {
    match value {
        Some("true" | "1") => Ok(Some(true)),
        Some("false" | "0") => Ok(Some(false)),
        None => Ok(None),
        _ => bail!("Malformed Firehose response flag"),
    }
}

fn parse_reply(element: Element) -> Result<Option<Reply>> {
    let attr = |key| element.attributes.get(key).map(String::as_str);
    let status = match attr("value") {
        Some("ACK") => Some(FirehoseStatus::Ack),
        Some("NAK") => Some(FirehoseStatus::Nak),
        None => None,
        _ => bail!("Malformed Firehose ACK/NAK"),
    };
    let raw_mode = parse_flag(attr("rawmode"))?;
    let restart = parse_flag(attr("AttemptRestart"))? == Some(true);
    let retry = parse_flag(attr("AttemptRetry"))? == Some(true);
    if restart && retry || (restart || retry) && status == Some(FirehoseStatus::Ack) {
        bail!("Contradictory Firehose response");
    }
    if restart {
        bail!("Firehose requested a restart. Re-enter EDL mode and try again.");
    }
    if retry {
        return Ok(None);
    }
    let Some(status) = status else {
        bail!("Missing Firehose ACK/NAK");
    };
    Ok(Some(Reply {
        element,
        status,
        raw_mode,
    }))
}

pub(crate) fn drain_power_ack(channel: &mut impl QdlChan) {
    let deadline = Instant::now() + POWER_DRAIN_TIMEOUT;
    for _ in 0..MAX_REPLY_PACKETS {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        channel.set_read_timeout(remaining);
        match channel.fill_buf() {
            Ok(bytes) if !bytes.is_empty() => {
                let len = bytes.len();
                channel.consume(len);
            }
            _ => return,
        }
    }
}

#[cfg(feature = "usb")]
pub fn is_usb_disconnect(error: &(dyn Error + 'static)) -> bool {
    find_error::<nusb::transfer::TransferError>(error)
        .is_some_and(|e| *e == nusb::transfer::TransferError::Disconnected)
}

#[cfg(not(feature = "usb"))]
pub fn is_usb_disconnect(_: &(dyn Error + 'static)) -> bool {
    false
}

pub fn find_error<'a, E: Error + 'static>(mut error: &'a (dyn Error + 'static)) -> Option<&'a E> {
    loop {
        if let Some(typed) = error.downcast_ref::<E>() {
            return Some(typed);
        }
        error = error
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .map(|inner| inner as &(dyn Error + 'static))
            .or_else(|| error.source())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        firehose_program_storage, firehose_read_storage, firehose_reset,
        parsers::firehose_negotiate,
        sahara::{SaharaMode, sahara_run},
        types::{FirehoseConfiguration, FirehoseResetMode},
    };
    use std::io::{BufRead, Cursor, Read, Write};

    const ACK: &[u8] = br#"<data><response value="ACK" /></data>"#;
    const START_ACK: &[u8] = br#"<data><response value="ACK" rawmode="true" /></data>"#;
    const CONFIGURE_ACK: &[u8] = br#"<data><response value="ACK" MaxPayloadSizeToTargetInBytes="4096" MaxPayloadSizeToTargetInBytesSupported="4096" MaxXMLSizeInBytes="4096" Version="1" MinVersionSupported="1" /></data>"#;
    const RETRY: &[u8] = br#"<data><response AttemptRetry="1" /></data>"#;
    const LOG: &[u8] = br#"<data><log value="INFO: End of supported functions" /></data>"#;

    struct Script {
        input: Cursor<Vec<u8>>,
        sent: Vec<Vec<u8>>,
        config: FirehoseConfiguration,
        uses_empty: bool,
        read_calls: usize,
        read_limit: usize,
        fault: Option<io::Error>,
    }

    impl Script {
        fn new(packets: &[&[u8]]) -> Self {
            Self {
                input: Cursor::new(packets.concat()),
                sent: Vec::new(),
                config: FirehoseConfiguration::default(),
                uses_empty: false,
                read_calls: 0,
                read_limit: usize::MAX,
                fault: None,
            }
        }
    }

    impl BufRead for Script {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            self.read_calls += 1;
            let data = self.input.fill_buf()?;
            if data.is_empty() && !self.uses_empty {
                return Err(self
                    .fault
                    .take()
                    .unwrap_or_else(|| io::ErrorKind::TimedOut.into()));
            }
            Ok(&data[..self.read_limit.min(data.len())])
        }

        fn consume(&mut self, n: usize) {
            self.input.consume(n);
        }
    }

    impl Read for Script {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = self.fill_buf()?.read(out)?;
            self.consume(n);
            Ok(n)
        }
    }

    impl Write for Script {
        fn write(&mut self, packet: &[u8]) -> io::Result<usize> {
            self.sent.push(packet.to_vec());
            Ok(packet.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl QdlChan for Script {
        fn fh_config(&self) -> &FirehoseConfiguration {
            &self.config
        }
        fn mut_fh_config(&mut self) -> &mut FirehoseConfiguration {
            &mut self.config
        }
    }

    #[test]
    fn only_the_welcome_exchange_accepts_a_log_in_place_of_ack() {
        assert!(firehose_read_welcome(&mut Script::new(&[LOG])).is_ok());
        let mut script = Script::new(&[LOG]);
        assert!(firehose_reset(&mut script, &FirehoseResetMode::Reset, 0).is_err());
        assert_eq!(script.sent.len(), 1);
    }

    #[test]
    fn a_split_reply_keeps_following_bytes_intact() {
        let mut script = Script::new(&[ACK, b"raw data"]);
        script.read_limit = 3;
        assert_eq!(read_reply(&mut script).unwrap().status, FirehoseStatus::Ack);
        let mut raw = [0; 8];
        script.read_exact(&mut raw).unwrap();
        assert_eq!(&raw, b"raw data");
    }

    #[test]
    fn endless_retry_and_empty_reads_are_bounded() {
        let mut retries = vec![RETRY; MAX_REPLY_PACKETS + 1];
        retries.push(ACK);
        let mut script = Script::new(&retries);
        assert!(firehose_reset(&mut script, &FirehoseResetMode::Reset, 0).is_err());
        assert_eq!(script.read_calls, MAX_REPLY_PACKETS);
        assert_eq!(script.sent.len(), 1);

        let mut script = Script::new(&[]);
        script.uses_empty = true;
        assert!(read_reply(&mut script).is_err());
        assert_eq!(script.read_calls, MAX_EMPTY_READS);
    }

    #[test]
    fn deep_or_unterminated_xml_cannot_trigger_a_stack_overflow() {
        let deep = format!(
            "<data>{}{}</data>",
            "<x>".repeat(MAX_XML_TAGS),
            "</x>".repeat(MAX_XML_TAGS)
        );
        assert!(read_reply(&mut Script::new(&[deep.as_bytes()])).is_err());
        let incomplete = vec![b'x'; MAX_XML_BYTES * 2];
        assert!(read_reply(&mut Script::new(&[&incomplete])).is_err());
    }

    #[test]
    fn configure_uses_one_retry_for_valid_size_negotiation_only() {
        let smaller =
            br#"<data><response value="NAK" MaxPayloadSizeToTargetInBytes="4096" /></data>"#;
        let mut good = Script::new(&[smaller, CONFIGURE_ACK]);
        assert!(firehose_negotiate(&mut good).is_ok());
        assert_eq!(good.config.send_buffer_size, 4096);
        assert_eq!(good.sent.len(), 2);
        assert!(
            good.sent[1]
                .windows(b"SkipStorageInit=\"0\"".len())
                .any(|s| s == b"SkipStorageInit=\"0\"")
        );

        for malformed in ["0", "99", "abc", "18446744073709551616"] {
            let reply = format!(
                r#"<data><response value="ACK" MaxPayloadSizeToTargetInBytes="{malformed}"/></data>"#
            );
            let mut script = Script::new(&[reply.as_bytes(), ACK]);
            assert!(firehose_negotiate(&mut script).is_err());
            assert_eq!(script.sent.len(), 1);
        }
        let mut twice = Script::new(&[smaller, smaller, CONFIGURE_ACK]);
        assert!(firehose_negotiate(&mut twice).is_err());
        assert_eq!(twice.sent.len(), 2);
        assert!(
            twice
                .sent
                .iter()
                .all(|p| !p.windows(6).any(|w| w == b"<power"))
        );
    }

    #[test]
    fn missing_payload_is_not_silently_padded_by_the_library() {
        let mut script = Script::new(&[START_ACK]);
        let mut data = &[][..];
        assert!(firehose_program_storage(&mut script, &mut data, "system", 1, 0, 0, "0").is_err());
        assert_eq!(script.sent.len(), 1);
    }

    #[test]
    fn receive_error_in_storage_read_is_returned_not_panicked() {
        let mut script = Script::new(&[START_ACK]);
        script.fault = Some(io::ErrorKind::ConnectionAborted.into());
        assert!(firehose_read_storage(&mut script, &mut io::sink(), 1, 0, 0, 0).is_err());
        assert_eq!(script.sent.len(), 1);
    }

    #[test]
    fn welcome_checks_its_entire_envelope_before_accepting_the_end_log() {
        for response in [
            r#"<response value="NAK" rawmode="false" />"#,
            r#"<response AttemptRestart="1" />"#,
            r#"<response value="ACK" /><response value="NAK" />"#,
        ] {
            let reply = format!(
                r#"<data><log value="INFO: End of supported functions" />{response}</data>"#
            );
            let mut script = Script::new(&[reply.as_bytes(), ACK]);
            assert!(firehose_read_welcome(&mut script).is_err());
            assert!(script.sent.is_empty());
        }
        let log_and_ack = br#"<data><log value="INFO: End of supported functions" /><response value="ACK" /></data>"#;
        assert!(firehose_read_welcome(&mut Script::new(&[log_and_ack])).is_ok());
    }

    #[test]
    fn duplicate_nested_or_contradictory_responses_never_qualify_as_an_ack() {
        for response in [
            r#"<response value="ACK" /><response value="ACK" />"#,
            r#"<response value="NAK" rawmode="false" /><response value="ACK" />"#,
            r#"<response value="ACK"><response value="NAK" /></response>"#,
            r#"<response value="ACK" AttemptRetry="1" />"#,
            r#"<response AttemptRetry="1" AttemptRestart="1" />"#,
        ] {
            let reply = format!("<data>{response}</data>");
            let mut script = Script::new(&[reply.as_bytes(), ACK]);
            let error = read_reply(&mut script).err().unwrap();
            assert!(find_error::<FirehoseNak>(error.as_ref()).is_none());
        }
    }

    #[test]
    fn configure_rejects_bare_or_incomplete_ack_instead_of_using_defaults() {
        for reply in [
            ACK,
            br#"<data><response value="ACK" MaxPayloadSizeToTargetInBytes="4096" /></data>"#,
        ] {
            let mut script = Script::new(&[reply, CONFIGURE_ACK]);
            assert!(firehose_negotiate(&mut script).is_err());
            assert_eq!(script.sent.len(), 1);
        }
    }

    #[test]
    fn malformed_sahara_packets_return_errors_without_writing() {
        let unknown = [0xfe, 0, 0, 0, 8, 0, 0, 0];
        let short_hello = [1, 0, 0, 0, 8, 0, 0, 0];
        let missing_image = [3, 0, 0, 0, 20, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
        for packet in [&unknown[..], &short_hello[..], &missing_image[..]] {
            let mut script = Script::new(&[packet]);
            assert!(
                sahara_run(
                    &mut script,
                    SaharaMode::WaitingForImage,
                    None,
                    &mut [],
                    Vec::new(),
                    false
                )
                .is_err()
            );
            assert!(script.sent.is_empty());
        }
    }
}
