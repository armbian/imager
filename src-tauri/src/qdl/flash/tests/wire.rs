// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::qdl::{SECTOR_SIZE_EMMC, SECTOR_SIZE_UFS, TAG_QDL_DISCONNECTED};
use nusb::transfer::TransferError;
use std::{
    collections::VecDeque,
    io::{self, BufRead, Write},
    sync::Mutex,
};

const ACK: &[u8] = br#"<data><response value="ACK" /></data>"#;
const START_ACK: &[u8] = br#"<data><response value="ACK" rawmode="true" /></data>"#;
const END_ACK: &[u8] = br#"<data><response value="ACK" rawmode="false" /></data>"#;
const CONFLICTING_END: &[u8] = br#"<data><response value="ACK" rawmode="false" /><response value="NAK" rawmode="false" /></data>"#;
const WELCOME: &[u8] = br#"<data><log value="INFO: End of supported functions" /></data>"#;
const CONFIGURE_ACK: &[u8] = br#"<data><response value="ACK" MaxPayloadSizeToTargetInBytes="4096" MaxPayloadSizeToTargetInBytesSupported="4096" MaxXMLSizeInBytes="4096" Version="1" MinVersionSupported="1" /></data>"#;
const NAK: &[u8] = br#"<data><response value="NAK" /></data>"#;
const IDLE_NAK: &[u8] = br#"<data><response value="NAK" rawmode="false" /></data>"#;
const RAW_NAK: &[u8] = br#"<data><response value="NAK" rawmode="true" /></data>"#;
const RESTART: &[u8] = br#"<data><response AttemptRestart="1" /></data>"#;

#[derive(Clone, Default)]
struct Wire(Arc<Mutex<Vec<Vec<u8>>>>);

impl Wire {
    fn packets(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().clone()
    }

    fn count(&self, tag: &[u8]) -> usize {
        self.packets()
            .iter()
            .filter(|packet| packet.windows(tag.len()).any(|s| s == tag))
            .count()
    }
}

struct MockUsb {
    wire: Wire,
    replies: VecDeque<&'static [u8]>,
    position: usize,
    on_exhausted: Option<io::Error>,
    fail_write: Option<(usize, io::Error)>,
    fail_flush: Option<(usize, io::Error)>,
    cancel_on_write: Option<(usize, Arc<FlashState>)>,
    writes: usize,
}

impl MockUsb {
    fn new(wire: &Wire, replies: &[&'static [u8]]) -> Self {
        Self {
            wire: wire.clone(),
            replies: replies.iter().copied().collect(),
            position: 0,
            on_exhausted: None,
            fail_write: None,
            fail_flush: None,
            cancel_on_write: None,
            writes: 0,
        }
    }
}

impl QdlReadWrite for MockUsb {}

impl BufRead for MockUsb {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        match self.replies.front() {
            Some(data) => Ok(&data[self.position..]),
            None => Err(self
                .on_exhausted
                .take()
                .unwrap_or_else(|| io::ErrorKind::TimedOut.into())),
        }
    }

    fn consume(&mut self, n: usize) {
        self.position += n;
        if self
            .replies
            .front()
            .is_some_and(|data| self.position == data.len())
        {
            self.position = 0;
            self.replies.pop_front();
        }
    }
}

impl Read for MockUsb {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.fill_buf()?.read(out)?;
        self.consume(n);
        Ok(n)
    }
}

impl Write for MockUsb {
    fn write(&mut self, packet: &[u8]) -> io::Result<usize> {
        let index = self.writes;
        self.writes += 1;
        if self
            .fail_write
            .as_ref()
            .is_some_and(|entry| entry.0 == index)
        {
            return Err(self.fail_write.take().unwrap().1);
        }
        self.wire.0.lock().unwrap().push(packet.to_vec());
        if let Some((when, state)) = self.cancel_on_write.as_ref() {
            if *when == index {
                state.is_cancelled.store(true, Ordering::SeqCst);
            }
        }
        Ok(packet.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self
            .fail_flush
            .as_ref()
            .is_some_and(|entry| entry.0 + 1 == self.writes)
        {
            return Err(self.fail_flush.take().unwrap().1);
        }
        Ok(())
    }
}

fn device(mock: MockUsb, storage: QdlStorage, chunk: usize) -> QdlDevice<MockUsb> {
    QdlDevice {
        rw: Box::new(mock),
        fh_cfg: FirehoseConfiguration {
            storage_type: storage.firehose_type(),
            storage_sector_size: storage.sector_size(),
            send_buffer_size: chunk,
            backend: QdlBackend::Usb,
            ..Default::default()
        },
    }
}

struct Ufs {
    dir: tempfile::TempDir,
    wire: Wire,
    state: Arc<FlashState>,
}

impl Ufs {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            wire: Wire::default(),
            state: Arc::new(FlashState::new()),
        }
    }

    fn run(&self, mock: MockUsb) -> Result<(), String> {
        let path = self.dir.path().join("image.img");
        fs::write(&path, vec![0x5a; SECTOR_SIZE_UFS + 1]).unwrap();
        let (file, len) = crate::flash::open_image(&path).unwrap();
        run_ufs_session(
            device(mock, QdlStorage::Ufs, SECTOR_SIZE_UFS),
            file,
            len,
            true,
            &self.state,
        )
    }
}

#[test]
fn completed_ufs_sends_one_normal_reset_on_ack_or_detach() {
    for detach in [false, true] {
        let rig = Ufs::new();
        let mut mock = MockUsb::new(&rig.wire, &[START_ACK, END_ACK]);
        if detach {
            mock.on_exhausted = Some(TransferError::Disconnected.into());
        } else {
            mock.replies.push_back(ACK);
        }
        assert_eq!(rig.run(mock), Ok(()));
        let packets = rig.wire.packets();
        assert_eq!(packets[1], vec![0x5a; SECTOR_SIZE_UFS]);
        assert_eq!(packets[2][0], 0x5a);
        assert!(packets[2][1..].iter().all(|&b| b == 0));
        assert!(packets[3].is_empty());
        assert_eq!(rig.wire.count(b"<power"), 1);
        assert_eq!(rig.wire.count(b"reset_to_edl"), 0);
        assert_eq!(*rig.state.qdl.stage.lock().unwrap(), STAGE_COMPLETE);
    }
}

#[test]
fn generic_program_nak_never_provisions_even_with_board_metadata() {
    for (reply, recovery_count) in [(NAK, 0), (RAW_NAK, 0), (IDLE_NAK, 1)] {
        let rig = Ufs::new();
        let err = rig.run(MockUsb::new(&rig.wire, &[reply, ACK])).unwrap_err();
        assert!(err.contains("No provisioning was attempted"), "{err}");
        assert!(err.contains("manual provisioning"), "{err}");
        assert_eq!(rig.wire.count(b"<program"), 1);
        assert_eq!(rig.wire.count(b"<ufs"), 0);
        assert_eq!(rig.wire.count(b"<power"), recovery_count);
        assert_eq!(rig.wire.count(b"reset_to_edl"), recovery_count);
    }
}

#[test]
fn final_stream_nak_requires_proven_idle_before_recovery() {
    for (reply, recovery_count) in [(NAK, 0), (RAW_NAK, 0), (IDLE_NAK, 1)] {
        let rig = Ufs::new();
        let err = rig
            .run(MockUsb::new(&rig.wire, &[START_ACK, reply, ACK]))
            .unwrap_err();
        assert!(err.contains("completed data stream"), "{err}");
        assert!(!err.contains("provision"), "{err}");
        assert_eq!(rig.wire.count(b"<power"), recovery_count);
    }
}

#[test]
fn failed_power_ack_never_sends_another_power_command() {
    for reply in [NAK, RESTART] {
        let rig = Ufs::new();
        let mock = MockUsb::new(&rig.wire, &[IDLE_NAK, reply, ACK]);
        assert!(rig.run(mock).unwrap_err().contains("program request"));
        assert_eq!(rig.wire.count(b"<power"), 1);
    }
}

#[test]
fn write_and_zlp_completion_errors_are_not_guessed_from_text() {
    for at_zlp in [false, true] {
        for (error, disconnected) in [
            (io::Error::from(TransferError::Disconnected), true),
            (io::Error::from(TransferError::Fault), false),
            (io::Error::from(TransferError::Stall), false),
            (io::Error::from(TransferError::Unknown(0xe000_02ed)), false),
            (io::Error::from(io::ErrorKind::TimedOut), false),
        ] {
            let rig = Ufs::new();
            let mut mock = MockUsb::new(&rig.wire, &[START_ACK, END_ACK]);
            if at_zlp {
                mock.fail_flush = Some((3, error));
            } else {
                mock.fail_write = Some((1, error));
            }
            let err = rig.run(mock).unwrap_err();
            assert_eq!(err.starts_with(TAG_QDL_DISCONNECTED), disconnected, "{err}");
            assert!(
                err.contains(if at_zlp { "ZLP" } else { "sending data" }),
                "{err}"
            );
            assert_eq!(rig.wire.count(b"<power"), 0);
            assert_eq!(rig.wire.packets().len(), if at_zlp { 4 } else { 1 });
        }
    }
}

#[test]
fn receive_disconnect_after_program_is_terminal_not_a_reset() {
    let rig = Ufs::new();
    let mut mock = MockUsb::new(&rig.wire, &[]);
    mock.on_exhausted = Some(TransferError::Disconnected.into());
    assert!(rig.run(mock).unwrap_err().starts_with(TAG_QDL_DISCONNECTED));
    assert_eq!(rig.wire.count(b"<program"), 1);
    assert_eq!(rig.wire.count(b"<power"), 0);
}

#[test]
fn cancellation_respects_the_current_wire_phase() {
    for (at, recovery_count) in [(1, 0), (3, 1)] {
        let rig = Ufs::new();
        let mut mock = MockUsb::new(&rig.wire, &[START_ACK, END_ACK, ACK]);
        mock.cancel_on_write = Some((at, rig.state.clone()));
        assert_eq!(rig.run(mock), Err(QDL_CANCELLED_ERROR.into()));
        assert_eq!(rig.wire.count(b"<power"), recovery_count);
        assert_eq!(rig.wire.count(b"reset_to_edl"), recovery_count);
    }
}

#[test]
fn unusable_payload_size_is_rejected_before_program_or_reset() {
    for size in [0, 1, SECTOR_SIZE_UFS - 1, SECTOR_SIZE_UFS + 1] {
        let wire = Wire::default();
        let mut dev = device(MockUsb::new(&wire, &[START_ACK]), QdlStorage::Ufs, size);
        let state = Arc::new(FlashState::new());
        let file = tempfile::tempfile().unwrap();
        let err = run_ufs_session(dev, file, SECTOR_SIZE_UFS as u64, true, &state).unwrap_err();
        assert!(err.contains("Unsupported Firehose transfer size"), "{err}");
        assert!(wire.packets().is_empty());
        dev = device(MockUsb::new(&wire, &[ACK]), QdlStorage::Ufs, size);
        assert!(firehose_negotiate(&mut dev).is_err());
        assert!(wire.packets().is_empty());
    }
}

#[test]
fn tar_patch_failure_uses_the_same_recovery_policy() {
    for (reply, power) in [(IDLE_NAK, 1), (RESTART, 0)] {
        let layout = arduino_layout("qdl-tar-wire", "../disk-sdcard.img.root");
        let xml = layout.flash_dir.join(RAWPROGRAM_XML);
        let contents = fs::read_to_string(&xml).unwrap();
        fs::write(
            &xml,
            contents.replace(&ROOTFS_WINDOW_SECTORS.to_string(), "8"),
        )
        .unwrap();
        fs::write(layout.flash_dir.join(PATCH_XML), br#"<data><patch filename="DISK" byte_offset="0" size_in_bytes="8" value="0" /></data>"#).unwrap();
        let wire = Wire::default();
        let mock = MockUsb::new(&wire, &[START_ACK, END_ACK, reply, ACK]);
        let state = Arc::new(FlashState::new());
        let dev = device(mock, QdlStorage::Emmc, 8 * SECTOR_SIZE_EMMC);
        assert!(
            run_tar_session(dev, &layout.flash_dir, &layout.root, None, &state)
                .unwrap_err()
                .contains("Patch command")
        );
        assert_eq!(wire.count(b"<patch"), 1);
        assert_eq!(wire.count(b"<power"), power);
        assert_eq!(wire.count(b"reset_to_edl"), power);
    }
}

#[test]
fn stale_welcome_ack_never_passes_configuration() {
    let wire = Wire::default();
    let mut dev = device(
        MockUsb::new(&wire, &[WELCOME, ACK, CONFIGURE_ACK]),
        QdlStorage::Ufs,
        SECTOR_SIZE_UFS,
    );
    assert!(firehose_read_welcome(&mut dev).is_ok());
    assert!(firehose_negotiate(&mut dev)
        .unwrap_err()
        .to_string()
        .contains("configure ACK did not report"));
    assert_eq!(wire.count(b"<configure"), 1);
    assert_eq!(wire.packets().len(), 1);
}

#[test]
fn bare_or_xml_mode_ack_cannot_start_sending_raw_bytes() {
    for reply in [ACK, END_ACK] {
        let rig = Ufs::new();
        assert!(rig
            .run(MockUsb::new(&rig.wire, &[reply, START_ACK, END_ACK]))
            .is_err());
        assert_eq!(rig.wire.count(b"<program"), 1);
        assert_eq!(rig.wire.packets().len(), 1);
    }
}

#[test]
fn ambiguous_end_of_raw_mode_never_sends_power() {
    for reply in [ACK, START_ACK, CONFLICTING_END] {
        let rig = Ufs::new();
        let error = rig
            .run(MockUsb::new(&rig.wire, &[START_ACK, reply, END_ACK]))
            .unwrap_err();
        assert!(
            error.contains("raw mode") || error.contains("Multiple Firehose responses"),
            "{error}"
        );
        assert!(!error.starts_with(TAG_QDL_DISCONNECTED));
        assert_eq!(rig.wire.packets().len(), 4);
        assert_eq!(rig.wire.count(b"<power"), 0);
    }
}

#[test]
fn tar_never_patches_after_an_unconfirmed_raw_completion() {
    for reply in [ACK, CONFLICTING_END] {
        let layout = arduino_layout("qdl-raw-exit", "../disk-sdcard.img.root");
        let xml = layout.flash_dir.join(RAWPROGRAM_XML);
        let contents = fs::read_to_string(&xml).unwrap();
        fs::write(
            &xml,
            contents.replace(&ROOTFS_WINDOW_SECTORS.to_string(), "8"),
        )
        .unwrap();
        fs::write(layout.flash_dir.join(PATCH_XML), br#"<data><patch filename="DISK" byte_offset="0" size_in_bytes="8" value="0" /></data>"#).unwrap();
        let wire = Wire::default();
        let mock = MockUsb::new(&wire, &[START_ACK, reply, END_ACK]);
        let state = Arc::new(FlashState::new());
        let dev = device(mock, QdlStorage::Emmc, 8 * SECTOR_SIZE_EMMC);
        assert!(run_tar_session(dev, &layout.flash_dir, &layout.root, None, &state).is_err());
        assert_eq!(wire.count(b"<patch"), 0);
        assert_eq!(wire.count(b"<power"), 0);
        assert_eq!(wire.packets().len(), 3);
    }
}
