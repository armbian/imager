// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! The writers against a simulated board that speaks Firehose and can go away, go silent or refuse.

use std::io::{BufRead, Error, ErrorKind, Read, Result, Write};
use std::sync::Mutex;

use qdl::firehose_program_storage;
use qdl::types::QdlReadWrite;

use super::super::TAG_QDL_DISCONNECTED;
use super::*;
use crate::config::flash::QDL_SILENT_READS;

const BLOCK: usize = 1024 * 1024;
const SECTOR: usize = 4096;
const LOG: &[u8] = b"<data><log value=\"flushing\"/></data>";
const WELCOME_END: &[u8] = b"<data><log value=\"INFO: End of supported functions\"/></data>";

#[derive(Default)]
struct Seen {
    commands: Vec<String>,
    /// Start sector and sectors of each write, in order.
    programs: Vec<(String, usize)>,
    data: Vec<u8>,
    writes: usize,
}

#[derive(Clone, Copy)]
enum Trouble {
    None,
    /// Greets with a log line, then sends another in place of the last answer or of the one to a configure or a nop.
    OnlyLogs,
    /// Stays silent for this many reads before the last answer.
    SlowAnswer(u32),
    ShortWrite,
    EmptyPacket,
    FailFrom(usize, ErrorKind),
    SilentFrom(usize, ErrorKind),
    Refuses(&'static str),
    /// Refuses this write command, counted from one.
    RefusesProgram(usize),
    /// The user cancels once the board has taken this many bytes.
    CancelAt(usize),
    /// The same, and the board goes away at once.
    CancelAndGone(usize),
    /// Answers without saying yes or no.
    NoValue,
    /// Uses blocks of the first size and could take the second.
    Blocks(usize, usize),
    /// Ends its welcome only when it is asked to configure.
    LateWelcome,
}

struct FakeUsb {
    seen: Arc<Mutex<Seen>>,
    trouble: Trouble,
    state: Arc<FlashState>,
    raw_left: usize,
    silent_reads: u32,
    empty_packet: bool,
    reply: Vec<u8>,
}

impl FakeUsb {
    fn answer(&mut self, value: &str) {
        self.reply
            .extend(format!("<data><response value=\"{value}\"/></data>").bytes());
    }

    fn configured(&mut self) {
        let (used, largest) = match self.trouble {
            Trouble::Blocks(used, largest) => (used, largest),
            _ => (BLOCK, BLOCK),
        };
        let answer = format!(
            r#"<data><response value="ACK" Version="1" MinVersionSupported="1" MaxXMLSizeInBytes="4096"
            MaxPayloadSizeToTargetInBytes="{used}" MaxPayloadSizeToTargetInBytesSupported="{largest}"/></data>"#
        );
        self.reply.extend(answer.bytes());
    }
}

impl Write for FakeUsb {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        // The real one takes no more in one write either.
        let buf = &buf[..buf.len().min(BLOCK)];
        let seen = self.seen.clone();
        let mut seen = seen.lock().unwrap();
        seen.writes += 1;
        match self.trouble {
            Trouble::FailFrom(n, kind) if seen.writes >= n => return Err(Error::from(kind)),
            Trouble::CancelAndGone(n) if seen.data.len() >= n => {
                return Err(Error::from(ErrorKind::ConnectionAborted))
            }
            Trouble::ShortWrite if self.raw_left > 0 => return Ok(buf.len() / 2),
            _ => {}
        }
        if self.raw_left > 0 {
            seen.data.extend(buf);
            self.raw_left -= buf.len();
            if let Trouble::CancelAt(n) | Trouble::CancelAndGone(n) = self.trouble {
                if seen.data.len() >= n {
                    self.state.is_cancelled.store(true, Ordering::SeqCst);
                }
            }
            if self.raw_left == 0 {
                match self.trouble {
                    Trouble::OnlyLogs => self.reply.extend(LOG),
                    Trouble::SlowAnswer(reads) => self.silent_reads = reads,
                    Trouble::EmptyPacket => {
                        (self.empty_packet, self.silent_reads) = (true, QDL_SILENT_READS)
                    }
                    _ => {}
                }
                if !matches!(self.trouble, Trouble::OnlyLogs) {
                    self.answer("ACK");
                }
            }
        } else if !buf.is_empty() {
            let xml = Element::parse(buf).expect("a command, not image data");
            let command = xml.children[0].as_element().unwrap();
            let number = |key: &str| command.attributes[key].parse::<usize>().unwrap();
            if command.name == "program" {
                let start = command.attributes["start_sector"].clone();
                seen.programs.push((start, number("num_partition_sectors")));
            }
            let refused = match self.trouble {
                Trouble::Refuses(name) => name == command.name,
                Trouble::RefusesProgram(n) => command.name == "program" && seen.programs.len() == n,
                _ => false,
            };
            let accepted = !refused && !matches!(self.trouble, Trouble::NoValue);
            if command.name == "program" && accepted {
                self.raw_left = number("num_partition_sectors") * number("SECTOR_SIZE_IN_BYTES");
            }
            seen.commands.push(command.name.clone());
            match self.trouble {
                Trouble::OnlyLogs if command.name != "program" => self.reply.extend(LOG),
                Trouble::LateWelcome => self.reply.extend(WELCOME_END),
                Trouble::NoValue => self
                    .reply
                    .extend(b"<data><response rawmode=\"true\"/></data>"),
                _ if refused => self.answer("NAK"),
                _ if command.name == "configure" => self.configured(),
                _ => self.answer("ACK"),
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

impl Read for FakeUsb {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let n = self.fill_buf()?.read(buf)?;
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for FakeUsb {
    fn fill_buf(&mut self) -> Result<&[u8]> {
        if let Trouble::SilentFrom(n, kind) = self.trouble {
            if self.seen.lock().unwrap().writes >= n {
                return Err(Error::from(kind));
            }
        }
        if std::mem::take(&mut self.empty_packet) {
            return Ok(&[]);
        }
        let silent = self.silent_reads > 0;
        self.silent_reads = self.silent_reads.saturating_sub(1);
        if silent || self.reply.is_empty() {
            return Err(Error::from(ErrorKind::TimedOut));
        }
        Ok(&self.reply)
    }

    fn consume(&mut self, amount: usize) {
        self.reply.drain(..amount);
    }
}

impl QdlReadWrite for FakeUsb {}

fn board(trouble: Trouble) -> (Board, Arc<Mutex<Seen>>) {
    board_with(trouble, &Arc::new(FlashState::new()))
}

fn board_with(trouble: Trouble, state: &Arc<FlashState>) -> (Board, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let usb = FakeUsb {
        seen: seen.clone(),
        trouble,
        state: state.clone(),
        raw_left: 0,
        silent_reads: 0,
        empty_packet: false,
        reply: match trouble {
            Trouble::None | Trouble::CancelAt(_) | Trouble::CancelAndGone(_) => Vec::new(),
            _ => LOG.to_vec(),
        },
    };
    let mut rw = Box::new(BoardLink::new(Box::new(usb), state.clone()));
    rw.phase = Phase::Answering;
    let device = QdlDevice {
        rw,
        fh_cfg: FirehoseConfiguration {
            storage_sector_size: SECTOR,
            backend: QdlBackend::Usb,
            skip_firehose_log: true,
            ..Default::default()
        },
        reset_on_drop: true,
    };
    (device, seen)
}

struct Outcome {
    result: std::result::Result<(), String>,
    seen: Seen,
}

/// Writes an image of `len` bytes, then drops the board as a failed flash does.
fn write_image(trouble: Trouble, len: usize, state: &Arc<FlashState>) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    fs::write(&image, vec![7; len]).unwrap();
    let (mut device, seen) = board_with(trouble, state);
    let result = write_ufs_image(&mut device, &image, len as u64, state).map_err(|e| e.to_string());
    drop(device);
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    Outcome { result, seen }
}

fn program_with(
    trouble: Trouble,
    reader: impl Read,
    state: &Arc<FlashState>,
    cancel_at: Option<u64>,
) -> (String, Seen) {
    let (mut device, seen) = board_with(trouble, state);
    let stop = device.rw.stop.clone();
    let progress = state.clone();
    let len = 4 * BLOCK;
    let mut reader = ImageReader::new(reader, len as u64, state.clone(), stop, move |sent| {
        if cancel_at == Some(sent) {
            progress.is_cancelled.store(true, Ordering::SeqCst);
        }
    });
    let sectors = len / SECTOR;
    let result = firehose_program_storage(&mut device, &mut reader, "system", sectors, 0, 0, "0");
    let message = format!("{:#}", result.unwrap_err());
    drop(device);
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    (message, seen)
}

#[test]
fn a_whole_image_arrives_with_only_its_last_sector_padded() {
    let len = 2 * BLOCK + SECTOR + 100;
    let state = Arc::new(FlashState::new());
    let Outcome { result, seen } = write_image(Trouble::None, len, &state);
    result.unwrap();
    assert_eq!(seen.data.len(), 2 * BLOCK + 2 * SECTOR);
    assert!(seen.data[..len].iter().all(|b| *b == 7));
    assert!(seen.data[len..].iter().all(|b| *b == 0));
    assert_eq!(
        state.written_bytes.load(Ordering::SeqCst),
        seen.data.len() as u64
    );
}

/// No two sectors alike, so that one in the wrong place is seen.
fn numbered(len: usize) -> Vec<u8> {
    (0..len as u32 / 4 + 1)
        .flat_map(u32::to_le_bytes)
        .take(len)
        .collect()
}

/// Writes `bytes` as one partition of 512 byte sectors, three in each piece, then drops the board.
fn write_partition(trouble: Trouble, attributes: &str, bytes: &[u8]) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("p"), bytes).unwrap();
    let xml = format!(r#"<data><program label="p" filename="p" {attributes}/></data>"#);
    fs::write(dir.path().join(RAWPROGRAM_XML), xml).unwrap();
    let program = TarProgram::read(dir.path(), dir.path()).unwrap();
    let state = Arc::new(FlashState::new());
    let (mut device, seen) = board_with(trouble, &state);
    device.fh_cfg.storage_sector_size = 512;
    device.fh_cfg.send_buffer_size = 512;
    device.rw.piece_bytes = 3 * 512;
    let result = program_partitions(&mut device, &program, &state).map_err(|e| e.to_string());
    drop(device);
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    Outcome { result, seen }
}

fn programs(seen: &Seen) -> Vec<(&str, usize)> {
    seen.programs
        .iter()
        .map(|(at, n)| (at.as_str(), *n))
        .collect()
}

#[test]
fn pieces_follow_each_other_and_never_pass_the_partition() {
    for (name, len, offset, want) in [
        ("less than a piece", 2 * 512, 0, vec![("100", 2)]),
        ("exactly a piece", 3 * 512, 0, vec![("100", 3)]),
        ("a sector more", 4 * 512, 0, vec![("100", 3), ("103", 1)]),
        ("a byte more", 3 * 512 + 1, 0, vec![("100", 3), ("103", 1)]),
        ("two pieces", 6 * 512, 0, vec![("100", 3), ("103", 3)]),
        (
            "bigger than the partition",
            20 * 512,
            0,
            vec![("100", 3), ("103", 3), ("106", 2)],
        ),
        (
            "from the middle of the file",
            9 * 512,
            5,
            vec![("100", 3), ("103", 1)],
        ),
    ] {
        let image = numbered(len);
        let attributes = format!(
            r#"num_partition_sectors="8" start_sector="100" file_sector_offset="{offset}""#
        );
        let Outcome { result, seen } = write_partition(Trouble::None, &attributes, &image);
        result.unwrap();
        assert_eq!(programs(&seen), want, "{name}");
        let sectors: usize = want.iter().map(|(_, n)| n).sum();
        let mut bytes = image[offset * 512..].to_vec();
        bytes.resize(sectors * 512, 0);
        assert_eq!(seen.data, bytes, "{name}");
    }
}

#[test]
fn a_ufs_image_is_counted_in_its_own_sectors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image.img");
    let image = numbered(5 * SECTOR);
    fs::write(&path, &image).unwrap();
    let (mut device, seen) = board(Trouble::None);
    device.rw.piece_bytes = 2 * SECTOR;
    let state = Arc::new(FlashState::new());
    let written = write_ufs_image(&mut device, &path, image.len() as u64, &state);
    assert!(written.is_ok());
    let seen = seen.lock().unwrap();
    assert_eq!(programs(&seen), [("0", 2), ("2", 2), ("4", 1)]);
    assert_eq!(seen.data, image);
}

#[test]
fn a_start_past_any_disk_is_refused_before_the_first_command() {
    let attributes = format!(
        r#"num_partition_sectors="8" start_sector="{}""#,
        u64::MAX - 3
    );
    let Outcome { result, seen } = write_partition(Trouble::None, &attributes, &numbered(8 * 512));
    assert!(result.unwrap_err().contains(TAG_IMAGE_INVALID));
    assert_eq!(seen.commands, ["power"]);
}

#[test]
fn a_cancel_ends_the_piece_and_restarts_the_board() {
    let image = numbered(8 * 512);
    let attributes = r#"num_partition_sectors="8" start_sector="100""#;
    // Sector the cancel comes after, and sectors the board ends up with.
    for (after, taken) in [(1, 3), (2, 3), (3, 3), (4, 6), (6, 6), (7, 8)] {
        let trouble = Trouble::CancelAt(after * 512);
        let Outcome { result, seen } = write_partition(trouble, attributes, &image);
        assert!(result.unwrap_err().contains(QDL_CANCELLED_ERROR), "{after}");
        assert_eq!(seen.data, image[..taken * 512], "{after}");
        assert_eq!(seen.commands.last().unwrap(), "power", "{after}");
    }
}

#[test]
fn a_cancel_after_the_last_data_is_a_finished_write() {
    let attributes = r#"num_partition_sectors="8" start_sector="100""#;
    let image = numbered(8 * 512);
    let Outcome { result, seen } = write_partition(Trouble::CancelAt(8 * 512), attributes, &image);
    result.unwrap();
    assert_eq!(seen.data, image);
}

#[test]
fn a_place_counted_from_the_end_is_written_whole_and_a_cancel_stops_it_at_once() {
    let attributes = r#"num_partition_sectors="8" start_sector="NUM_DISK_SECTORS-8.""#;
    let image = numbered(8 * 512);
    let whole = write_partition(Trouble::None, attributes, &image);
    whole.result.unwrap();
    assert_eq!(programs(&whole.seen), [("NUM_DISK_SECTORS-8.", 8)]);
    assert_eq!(whole.seen.data, image);

    let Outcome { result, seen } = write_partition(Trouble::CancelAt(2 * 512), attributes, &image);
    assert!(result.unwrap_err().contains(QDL_CANCELLED_ERROR));
    assert_eq!(seen.data, image[..2 * 512]);
    // A restart would be taken for image data.
    assert_eq!(seen.commands, ["program"]);
}

#[test]
fn only_a_no_to_the_first_command_reads_as_a_blank_module() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image.img");
    fs::write(&path, numbered(4 * SECTOR)).unwrap();
    for (piece, is_blank) in [(1, true), (2, false)] {
        let (mut device, seen) = board(Trouble::RefusesProgram(piece));
        device.rw.piece_bytes = 2 * SECTOR;
        let state = Arc::new(FlashState::new());
        let refused = write_ufs_image(&mut device, &path, 4 * SECTOR as u64, &state).unwrap_err();
        assert_eq!(matches!(refused, ProgramError::Refused(_)), is_blank);
        if !is_blank {
            let text = refused.to_string();
            assert!(
                text.starts_with(TAG_QDL_ERROR) && text.contains("sector 2"),
                "{text}"
            );
        }
        assert_eq!(seen.lock().unwrap().data.len(), (piece - 1) * 2 * SECTOR);
    }
}

#[test]
fn a_board_lost_after_the_cancel_is_disconnected_and_told_nothing() {
    let attributes = r#"num_partition_sectors="8" start_sector="100""#;
    let trouble = Trouble::CancelAndGone(512);
    let Outcome { result, seen } = write_partition(trouble, attributes, &numbered(8 * 512));
    assert!(result.unwrap_err().contains(TAG_QDL_DISCONNECTED));
    assert_eq!(seen.commands, ["program"]);
}

struct BadDisk(usize);

impl Read for BadDisk {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.0 -= 1;
        match self.0 {
            0 => Err(Error::other("bad sector")),
            1 => Err(Error::from(ErrorKind::Interrupted)),
            _ => {
                let n = buf.len().min(BLOCK / 2);
                buf[..n].fill(7);
                Ok(n)
            }
        }
    }
}

#[test]
fn an_unreadable_image_stops_before_its_block_is_sent() {
    let state = Arc::new(FlashState::new());
    let (message, seen) = program_with(Trouble::None, BadDisk(5), &state, None);
    assert!(message.contains(TAG_QDL_ERROR) && message.contains("bad sector"));
    assert_eq!(seen.data, vec![7; BLOCK]);
    assert_eq!(seen.commands, ["program"]);
}

#[test]
fn an_image_that_became_shorter_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    fs::write(&image, vec![7; BLOCK]).unwrap();
    let (mut device, seen) = board(Trouble::None);
    let state = Arc::new(FlashState::new());
    let shorter = write_ufs_image(&mut device, &image, 2 * BLOCK as u64, &state)
        .unwrap_err()
        .to_string();
    assert!(shorter.contains(TAG_QDL_ERROR) && shorter.contains("shorter"));
    assert_eq!(seen.lock().unwrap().data.len(), BLOCK);
}

#[test]
fn an_empty_partition_file_is_skipped_and_a_broken_entry_refused() {
    let read = |len: Option<usize>, sectors: u32, offset: u32| {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("rootfs"), [7]).unwrap();
        if let Some(len) = len {
            fs::write(dir.path().join("boot"), vec![7; len]).unwrap();
        }
        let xml = format!(
            r#"<data><program label="boot" filename="boot" num_partition_sectors="{sectors}" file_sector_offset="{offset}"/>
            <program label="rootfs" filename="rootfs" num_partition_sectors="1"/></data>"#
        );
        fs::write(dir.path().join(RAWPROGRAM_XML), xml).unwrap();
        TarProgram::read(dir.path(), dir.path())
    };
    for (len, sectors, offset) in [(None, 4, 0), (Some(1024), 4, 2), (Some(1024), 0, 0)] {
        let refused = read(len, sectors, offset).err().unwrap();
        assert!(refused.contains(TAG_IMAGE_INVALID), "{refused}");
    }
    assert!(read(Some(0), 4, 0).unwrap().entries[0].file.is_none());
    assert!(read(Some(1025), 4, 2).unwrap().entries[0].file.is_some());
}

#[test]
fn an_archive_with_only_empty_files_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("boot"), []).unwrap();
    let xml = r#"<data><program filename="boot" num_partition_sectors="4"/></data>"#;
    fs::write(dir.path().join(RAWPROGRAM_XML), xml).unwrap();
    let refused = TarProgram::read(dir.path(), dir.path()).err().unwrap();
    assert!(refused.contains(TAG_IMAGE_INVALID), "{refused}");
}

#[test]
fn a_lost_or_silent_board_ends_the_write_once() {
    // Write 1 is the command, 2 to 4 the data, 5 the end marker.
    for kind in [
        ErrorKind::ConnectionAborted,
        ErrorKind::TimedOut,
        ErrorKind::Interrupted,
    ] {
        for at in 1..=5 {
            let state = Arc::new(FlashState::new());
            let trouble = Trouble::FailFrom(at, kind);
            let Outcome { result, seen } = write_image(trouble, 3 * BLOCK, &state);
            let message = result.unwrap_err();
            assert!(
                message.contains(TAG_QDL_DISCONNECTED),
                "{kind} at {at}: {message}"
            );
            assert_eq!(seen.writes, at, "{kind} at {at}");
        }
    }
}

#[test]
fn a_board_that_goes_away_before_answering_is_disconnected() {
    for at in [1, 5] {
        let state = Arc::new(FlashState::new());
        let trouble = Trouble::SilentFrom(at, ErrorKind::ConnectionAborted);
        let Outcome { result, seen } = write_image(trouble, 3 * BLOCK, &state);
        assert!(result.unwrap_err().contains(TAG_QDL_DISCONNECTED));
        assert_eq!(seen.writes, at);
    }
}

#[test]
fn a_refused_command_still_resets_the_board() {
    let state = Arc::new(FlashState::new());
    let refused = write_image(Trouble::Refuses("program"), BLOCK, &state);
    assert!(refused.result.unwrap_err().contains("NAKed"));
    assert_eq!(refused.seen.commands, ["program", "power"]);
    assert!(refused.seen.data.is_empty());
}

#[test]
fn image_data_that_reads_like_a_restart_is_still_data() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    let data = b"<power  ".repeat(3 * BLOCK / 8);
    fs::write(&image, &data).unwrap();
    let (mut device, seen) = board(Trouble::None);
    let state = Arc::new(FlashState::new());
    write_ufs_image(&mut device, &image, data.len() as u64, &state).unwrap();
    assert!(device.rw.phase == Phase::Answering);
    assert!(seen.lock().unwrap().data == data);
}

#[test]
fn a_loader_that_holds_a_restart_is_sent_whole() {
    let (mut device, seen) = board(Trouble::None);
    device.reset_on_drop = false;
    device.rw.phase = Phase::Loading;
    for _ in 0..2 {
        device.write_all(b"<data><power/></data>").unwrap();
    }
    assert_eq!(seen.lock().unwrap().commands, ["power", "power"]);
}

#[test]
fn a_denied_permission_is_not_a_failed_connection() {
    for denied in [
        "permission denied (errno 1)",
        "failed to open device (errno 13)",
    ] {
        assert!(open_failed(denied, None).starts_with(TAG_QDL_PERMISSION_DENIED));
    }
    assert!(open_failed("interface not found", None).starts_with(TAG_QDL_CONNECTION_FAILED));
}

#[test]
fn an_error_on_opening_never_names_the_serial_number() {
    let gone = "Found no devices in EDL mode with serial number ABCD1234";
    assert!(!open_failed(gone, Some("ABCD1234")).contains("ABCD1234"));
}

#[test]
fn a_refused_restart_is_sent_only_once() {
    let (mut device, seen) = board(Trouble::Refuses("power"));
    let refused = firehose_reset(&mut device, &FirehoseResetMode::Reset, 0).unwrap_err();
    assert!(refused.to_string().contains("refused to restart"));
    assert!(device.rw.phase == Phase::Listening);
    drop(device);
    assert_eq!(seen.lock().unwrap().commands, ["power"]);
}

#[test]
fn a_configuration_answered_only_by_a_log_line_fails() {
    let (mut device, seen) = board(Trouble::OnlyLogs);
    device.rw.phase = Phase::Listening;
    let silent = configure(&mut device).unwrap_err();
    assert!(silent.contains(TAG_QDL_DISCONNECTED), "{silent}");
    drop(device);
    assert_eq!(seen.lock().unwrap().commands, ["configure"]);
}

#[test]
fn a_late_welcome_line_is_not_the_answer_to_configure() {
    let (mut device, _) = board(Trouble::LateWelcome);
    device.rw.phase = Phase::Listening;
    let refused = configure(&mut device).unwrap_err();
    assert!(refused.starts_with(TAG_QDL_ERROR), "{refused}");
}

#[test]
fn a_refused_configuration_does_not_read_as_a_lost_connection() {
    let (mut device, seen) = board(Trouble::Refuses("configure"));
    device.rw.phase = Phase::Listening;
    let refused = configure(&mut device).unwrap_err();
    assert!(refused.starts_with(TAG_QDL_ERROR), "{refused}");
    assert!(!refused.contains(TAG_QDL_DISCONNECTED));
    drop(device);
    assert_eq!(seen.lock().unwrap().commands, ["configure", "power"]);
}

#[test]
fn a_board_with_unusual_blocks_gets_whole_sectors_of_one_megabyte_at_most() {
    let whole = |bytes: usize| bytes / SECTOR * SECTOR;
    for (used, largest, expected) in [
        (BLOCK, 4 * BLOCK, BLOCK),
        (4 * BLOCK, 4 * BLOCK, BLOCK),
        (5000, 1_000_000, whole(1_000_000)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("image.img");
        fs::write(&image, vec![7; 3 * BLOCK]).unwrap();
        let (mut device, seen) = board(Trouble::Blocks(used, largest));
        device.rw.phase = Phase::Listening;
        configure(&mut device).unwrap();
        assert_eq!(device.fh_cfg.send_buffer_size, expected);
        let state = Arc::new(FlashState::new());
        write_ufs_image(&mut device, &image, 3 * BLOCK as u64, &state).unwrap();
        assert_eq!(seen.lock().unwrap().data, vec![7; 3 * BLOCK]);
    }
}

#[test]
fn a_board_that_takes_less_than_a_sector_is_refused() {
    let (mut device, _) = board(Trouble::Blocks(1000, 1000));
    device.rw.phase = Phase::Listening;
    let refused = configure(&mut device).unwrap_err();
    assert!(refused.starts_with(TAG_QDL_ERROR) && refused.contains("block size"));
}

#[test]
fn a_malformed_answer_is_an_error_and_the_board_is_reset() {
    let state = Arc::new(FlashState::new());
    let Outcome { result, seen } = write_image(Trouble::NoValue, BLOCK, &state);
    assert!(result.unwrap_err().contains("malformed data"));
    assert_eq!(seen.commands, ["program", "power"]);
    assert!(seen.data.is_empty());
}

#[test]
fn a_cancel_before_the_first_block_never_reads_as_a_refusal() {
    let state = Arc::new(FlashState::new());
    state.is_cancelled.store(true, Ordering::SeqCst);
    let Outcome { result, seen } = write_image(Trouble::None, BLOCK, &state);
    let message = result.unwrap_err();
    assert!(message.ends_with(QDL_CANCELLED_ERROR) && !message.contains("NAKed"));
    assert!(seen.data.is_empty());
}

#[test]
fn silence_is_never_taken_for_a_written_image() {
    for trouble in [
        Trouble::OnlyLogs,
        Trouble::SlowAnswer(QDL_SILENT_READS),
        Trouble::EmptyPacket,
    ] {
        let state = Arc::new(FlashState::new());
        let Outcome { result, seen } = write_image(trouble, BLOCK, &state);
        assert!(result.unwrap_err().contains(TAG_QDL_DISCONNECTED));
        assert_eq!(seen.commands, ["program"]);
    }
    let state = Arc::new(FlashState::new());
    let slow = write_image(Trouble::SlowAnswer(QDL_SILENT_READS - 1), BLOCK, &state);
    slow.result.unwrap();
}

#[test]
fn a_cancel_is_heard_while_waiting_for_the_last_answer() {
    let state = Arc::new(FlashState::new());
    let all = 4 * BLOCK;
    let image = std::io::repeat(7);
    let (message, seen) = program_with(Trouble::SlowAnswer(2), image, &state, Some(all as u64));
    assert!(message.contains(QDL_CANCELLED_ERROR), "{message}");
    assert_eq!(seen.data.len(), all);
    assert_eq!(seen.commands, ["program"]);
}

#[test]
fn a_block_only_partly_taken_stops_the_write() {
    let state = Arc::new(FlashState::new());
    let Outcome { result, seen } = write_image(Trouble::ShortWrite, 3 * BLOCK, &state);
    let message = result.unwrap_err();
    assert!(message.contains(TAG_QDL_ERROR) && message.contains("bytes"));
    assert_eq!((seen.commands.len(), seen.writes), (1, 2));
}

#[test]
fn trouble_while_the_loader_starts_is_left_to_the_crate() {
    let (mut device, _) = board(Trouble::None);
    device.reset_on_drop = false;
    device.rw.phase = Phase::Loading;
    let silent = device.read(&mut [0; 8]).unwrap_err();
    assert_eq!(silent.kind(), ErrorKind::TimedOut);
    assert!(device.rw.stop.check().is_ok());
    device.write_all(b"<data><nop/></data>").unwrap();
    assert!(!device.fill_buf().unwrap().is_empty());

    let (mut device, seen) = board(Trouble::FailFrom(1, ErrorKind::Interrupted));
    device.reset_on_drop = false;
    device.rw.phase = Phase::Loading;
    device.write_all(b"loader").unwrap_err();
    assert_eq!(seen.lock().unwrap().writes, 1);
}

#[test]
fn a_board_silent_before_the_write_is_disconnected_and_still_reset() {
    let (mut device, seen) = board(Trouble::SilentFrom(0, ErrorKind::TimedOut));
    device.rw.phase = Phase::Listening;
    let silent = firehose_read(&mut device, firehose_parser_ack_nak).unwrap_err();
    assert!(silent.to_string().contains(TAG_QDL_DISCONNECTED));
    drop(device);
    assert_eq!(seen.lock().unwrap().commands, ["power"]);

    let (mut device, _) = board(Trouble::OnlyLogs);
    device.reset_on_drop = false;
    device.rw.phase = Phase::Listening;
    device.write_all(b"<data><nop/></data>").unwrap();
    firehose_read(&mut device, firehose_parser_ack_nak).unwrap();
}

fn two_partitions(patch: &str) -> (tempfile::TempDir, TarProgram) {
    let dir = tempfile::tempdir().unwrap();
    let mut xml = String::from("<data>");
    for (name, sector) in [("boot", 0), ("rootfs", 8)] {
        fs::write(dir.path().join(name), [7; 700]).unwrap();
        xml += &format!(
            r#"<program label="{name}" filename="{name}" num_partition_sectors="4" start_sector="{sector}"/>"#
        );
    }
    fs::write(dir.path().join(RAWPROGRAM_XML), xml + "</data>").unwrap();
    fs::write(dir.path().join(PATCH_XML), patch).unwrap();
    let program = TarProgram::read(dir.path(), dir.path()).unwrap();
    (dir, program)
}

#[test]
fn a_cancel_between_partitions_resets_the_board() {
    let (_dir, program) = two_partitions("<patches/>");
    let (mut device, seen) = board(Trouble::None);
    device.fh_cfg.storage_sector_size = QdlStorage::Emmc.sector_size();
    let state = Arc::new(FlashState::new());
    program_partitions(&mut device, &program, &state).unwrap();
    state.is_cancelled.store(true, Ordering::SeqCst);
    let cancelled = program_partitions(&mut device, &program, &state);
    assert_eq!(cancelled.unwrap_err().to_string(), QDL_CANCELLED_ERROR);
    drop(device);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.commands, ["program", "program", "power"]);
    let partition = [vec![7; 700], vec![0; 2 * 512 - 700]].concat();
    assert_eq!(seen.data, partition.repeat(2));
}

#[test]
fn only_the_sectors_with_data_are_written_and_never_past_the_partition() {
    for (name, len, offset, sectors) in [
        ("one byte", 1, 0, 1),
        ("whole sectors", 1024, 0, 2),
        ("a last sector half full", 1025, 0, 3),
        ("as big as the partition", 2048, 0, 4),
        ("bigger than the partition", 5000, 0, 4),
        ("from the middle of the file", 1025, 2, 1),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("boot"), vec![7; len]).unwrap();
        let xml = format!(
            r#"<data><program label="boot" filename="boot" num_partition_sectors="4" file_sector_offset="{offset}"/></data>"#
        );
        fs::write(dir.path().join(RAWPROGRAM_XML), xml).unwrap();
        let program = TarProgram::read(dir.path(), dir.path()).unwrap();
        let (mut device, seen) = board(Trouble::None);
        device.fh_cfg.storage_sector_size = 512;
        let state = Arc::new(FlashState::new());
        program_partitions(&mut device, &program, &state).unwrap();
        let mut want = vec![7; (len - offset * 512).min(sectors * 512)];
        want.resize(sectors * 512, 0);
        assert_eq!(seen.lock().unwrap().data, want, "{name}");
        let progress = [&state.total_bytes, &state.written_bytes];
        let progress = progress.map(|bytes| bytes.load(Ordering::SeqCst));
        assert_eq!(progress, [sectors as u64 * 512; 2], "{name}");
    }
}

#[test]
fn a_refused_patch_keeps_its_own_message() {
    let patch = r#"<patches><patch filename="DISK" byte_offset="1" size_in_bytes="1" value="0"/></patches>"#;
    let (dir, _) = two_partitions(patch);
    let (mut device, _) = board(Trouble::Refuses("patch"));
    let message = patch_from_xml(&mut device, &dir.path().join(PATCH_XML)).unwrap_err();
    assert!(message.contains("Couldn't patch"), "{message}");
}

/// Says what it was given and takes everything it is sent.
struct ScriptedUsb(std::io::Cursor<Vec<u8>>);

impl Write for ScriptedUsb {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

impl std::io::Read for ScriptedUsb {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.0.read(buf)
    }
}

impl BufRead for ScriptedUsb {
    fn fill_buf(&mut self) -> Result<&[u8]> {
        self.0.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.0.consume(amount);
    }
}

impl QdlReadWrite for ScriptedUsb {}

#[test]
fn a_refused_loader_tells_the_code_of_the_board_and_where_it_stopped() {
    let read_data = [3u32, 20, 13, 0, 4];
    let read_data_64 = [0x12u32, 32, 13, 0, 2, 0, 1, 0];
    let nothing = [3u32, 20, 13, 0, 0];
    let refused = [4u32, 16, 13, 0x0c];
    for (name, words, want) in [
        (
            "after a part",
            [&read_data[..], &refused[..]].concat(),
            Some("status 0xc after asking for 4 bytes at 0"),
        ),
        (
            "after a part, asked in 64 bits",
            [&read_data_64[..], &refused[..]].concat(),
            Some("status 0xc after asking for 1 bytes at 2"),
        ),
        (
            "after asking for nothing, twice",
            [&nothing[..], &nothing[..], &refused[..]].concat(),
            Some("status 0xc after asking for 0 bytes at 0"),
        ),
        (
            "at once",
            refused.to_vec(),
            Some("status 0xc before asking for any of it"),
        ),
        ("silence", vec![], None),
    ] {
        let said = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let usb = ScriptedUsb(std::io::Cursor::new(said));
        let mut device = QdlDevice {
            rw: Box::new(BoardLink::new(Box::new(usb), Arc::new(FlashState::new()))),
            fh_cfg: FirehoseConfiguration::default(),
            reset_on_drop: false,
        };
        let error = upload_loader(&mut device, vec![7u8; 4]).unwrap_err();
        assert!(
            error.starts_with(TAG_QDL_CONNECTION_FAILED),
            "{name}: {error}"
        );
        assert_eq!(device.rw.loader_refusal().as_deref(), want, "{name}");
        assert!(want.is_none_or(|text| error.contains(text)), "{name}");
    }
}

/// A UFS archive with the system on LUN 0 and the first boot stage on LUNs 1 and 2.
fn ufs_archive(provision: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (lun, label, sectors) in [(0, "rootfs", 3), (1, "xbl_a", 1), (2, "xbl_a", 1)] {
        fs::write(dir.path().join(label), numbered(sectors * SECTOR)).unwrap();
        let program = format!(
            r#"<data><program label="{label}" filename="{label}" SECTOR_SIZE_IN_BYTES="4096"
            num_partition_sectors="8" physical_partition_number="{lun}" start_sector="{lun}0"/></data>"#
        );
        fs::write(dir.path().join(format!("rawprogram{lun}.xml")), program).unwrap();
        let patch = format!(
            r#"<patches><patch filename="DISK" physical_partition_number="{lun}" value="0"/></patches>"#
        );
        fs::write(dir.path().join(format!("patch{lun}.xml")), patch).unwrap();
    }
    if provision {
        let layout =
            r#"<data><ufs LUNum="0" bLUEnable="1"/><ufs LUNtoGrow="0" commit="1"/></data>"#;
        fs::write(dir.path().join(PROVISION_XML), layout).unwrap();
    }
    dir
}

fn write_ufs_archive(trouble: Trouble, provision: bool) -> Outcome {
    let dir = ufs_archive(provision);
    let plan = TarProgram::read(dir.path(), dir.path()).unwrap();
    assert_eq!(plan.storage, QdlStorage::Ufs);
    let state = Arc::new(FlashState::new());
    let (mut device, seen) = board_with(trouble, &state);
    let result = write_archive(&mut device, dir.path(), &plan, &state);
    drop(device);
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    Outcome { result, seen }
}

const WHOLE_UFS_ARCHIVE: [&str; 8] = [
    "program",
    "program",
    "program",
    "patch",
    "patch",
    "patch",
    "setbootablestoragedrive",
    "power",
];

#[test]
fn a_ufs_archive_fills_every_lun_and_the_system_comes_last() {
    let Outcome { result, seen } = write_ufs_archive(Trouble::None, true);
    result.unwrap();
    assert_eq!(programs(&seen), [("10", 1), ("20", 1), ("0", 3)]);
    assert_eq!(seen.commands, WHOLE_UFS_ARCHIVE);
}

#[test]
fn a_blank_module_gets_the_layout_of_the_archive() {
    let Outcome { result, seen } = write_ufs_archive(Trouble::RefusesProgram(1), true);
    result.unwrap();
    let setup = ["program", "configure", "ufs", "ufs", "configure"];
    assert_eq!(seen.commands[..5], setup);
    assert_eq!(seen.commands[5..], WHOLE_UFS_ARCHIVE);
}

#[test]
fn a_module_is_never_set_up_without_a_layout_or_after_the_first_write() {
    for (refused, provision) in [(1, false), (2, true), (3, true)] {
        let Outcome { result, seen } =
            write_ufs_archive(Trouble::RefusesProgram(refused), provision);
        let blank = result.unwrap_err().contains(TAG_QDL_UFS_BLANK);
        assert_eq!(blank, refused == 1);
        assert!(!seen.commands.iter().any(|name| name == "ufs"), "{refused}");
    }
}

#[test]
fn a_board_without_a_bootable_lun_is_a_failed_flash() {
    let trouble = Trouble::Refuses("setbootablestoragedrive");
    assert!(write_ufs_archive(trouble, true).result.is_err());
}
