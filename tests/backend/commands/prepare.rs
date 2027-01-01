// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::autoconfig::tests::{armbian_disk, preset_in};
use crate::devices::BlockDevice;
use crate::utils::test_archives::{compressed, noise};
use std::cell::{Cell, RefCell};

const DISK: u64 = 1 << 30;

struct Disk(DiskIdentity);

impl AsRef<DiskIdentity> for Disk {
    fn as_ref(&self) -> &DiskIdentity {
        &self.0
    }
}

fn block_device() -> BlockDevice {
    BlockDevice {
        path: "/dev/sdx".into(),
        name: "sdx".into(),
        size: DISK,
        size_formatted: String::new(),
        model: "Card reader".into(),
        is_removable: true,
        is_system: false,
        bus_type: None,
        is_read_only: false,
    }
}

struct Fixture {
    root: tempfile::TempDir,
    state: Arc<FlashState>,
}

fn fixture() -> Fixture {
    Fixture {
        root: tempfile::tempdir().unwrap(),
        state: Arc::new(FlashState::new()),
    }
}

impl Fixture {
    fn image(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn job(&self, image: &Path, profile: Option<AutoconfigConfig>) -> ImageJob {
        ImageJob {
            image: image.into(),
            copies: self.root.path().join("copies"),
            profile,
            state: self.state.clone(),
        }
    }

    fn copies_left(&self) -> usize {
        std::fs::read_dir(self.root.path().join("copies")).map_or(0, |entries| entries.count())
    }

    async fn write(
        &self,
        image: &Path,
        scans: &[Result<BlockDevice, AppError>],
    ) -> (Result<(), AppError>, Option<Vec<u8>>) {
        let written = RefCell::new(None);
        let scan = Cell::new(0);
        let result = prepare_and_write(
            self.job(image, None),
            || {
                let found = scans[scan.get()].clone();
                scan.set(scan.get() + 1);
                async { found.map(|device| Disk(DiskIdentity::of(&device))) }
            },
            |image, _| {
                *written.borrow_mut() = Some(std::fs::read(image.path()).unwrap());
                async { Ok(()) }
            },
        )
        .await;
        (result, written.into_inner())
    }
}

fn profile() -> AutoconfigConfig {
    serde_json::from_value(serde_json::json!({ "userName": "anna", "userPassword": "test only" }))
        .unwrap()
}

#[tokio::test]
async fn a_raw_image_without_a_profile_is_read_from_its_own_place() {
    let f = fixture();
    let image = f.image("a.img", &[7; 4096]);

    let source = prepare_image(f.job(&image, None), None).await.unwrap();

    assert!(matches!(&source, ImageSource::File(path) if *path == image));
    drop(source);
    assert!(image.exists());
}

#[tokio::test]
async fn a_profile_changes_the_copy_and_never_the_image() {
    let f = fixture();
    let Some(disk) = armbian_disk(f.root.path()) else {
        return;
    };
    for (name, content) in [
        ("raw.img", disk.clone()),
        ("a.img.xz", compressed(&disk, "xz")),
    ] {
        let image = f.image(name, &content);

        let source = prepare_image(f.job(&image, Some(profile())), Some(DISK))
            .await
            .unwrap();

        assert!(matches!(source, ImageSource::Copy(_)), "{name}");
        assert_eq!(f.copies_left(), 1, "{name}: one copy, not two");
        assert!(preset_in(source.path()).contains("PRESET_USER_NAME=\"anna\"\n"));
        drop(source);
        assert_eq!(f.copies_left(), 0, "{name}");
        assert!(std::fs::read(&image).unwrap() == content, "{name} changed");
    }
}

#[tokio::test]
async fn a_profile_that_is_wrong_by_itself_is_refused_before_the_unpack() {
    let f = fixture();
    let image = f.image("a.img.xz", b"never opened");
    let mut wrong = profile();
    wrong.user_name = Some("0 no".into());

    let error = prepare_image(f.job(&image, Some(wrong)), None)
        .await
        .unwrap_err();

    assert!(
        matches!(&error, PrepError::Failed(e) if e.code() == ErrorCode::AutoconfigUserNameInvalid),
        "{error:?}"
    );
}

#[tokio::test]
async fn an_archive_is_written_unpacked_and_only_the_archive_is_left() {
    let f = fixture();
    let content = noise(50_000);
    let archive = compressed(&content, "xz");
    let image = f.image("a.img.xz", &archive);

    let (result, written) = f
        .write(&image, &[Ok(block_device()), Ok(block_device())])
        .await;

    assert_eq!(result, Ok(()));
    assert!(written.unwrap() == content);
    assert_eq!(f.copies_left(), 0);
    assert!(std::fs::read(&image).unwrap() == archive);
}

#[tokio::test]
async fn a_disk_swapped_during_the_unpack_is_never_written() {
    let with = |change: fn(&mut BlockDevice)| {
        let mut device = block_device();
        change(&mut device);
        Ok(device)
    };
    for (what, second, code) in [
        (
            "path",
            with(|d| d.path = "/dev/sdy".into()),
            ErrorCode::DeviceChanged,
        ),
        ("size", with(|d| d.size *= 2), ErrorCode::DeviceChanged),
        (
            "model",
            with(|d| d.model = "Another".into()),
            ErrorCode::DeviceChanged,
        ),
        (
            "system",
            with(|d| d.is_system = true),
            ErrorCode::DeviceChanged,
        ),
        (
            "gone",
            Err(AppError::new(ErrorCode::DeviceNotFound, "x")),
            ErrorCode::DeviceNotFound,
        ),
    ] {
        for name in ["a.img.xz", "a.img"] {
            let f = fixture();
            let content = if name.ends_with(".xz") {
                compressed(&[7; 4096], "xz")
            } else {
                vec![7; 4096]
            };
            let image = f.image(name, &content);

            let (result, written) = f.write(&image, &[Ok(block_device()), second.clone()]).await;

            let error = result.unwrap_err();
            assert_eq!(error.code(), code, "{what}, {name}: {error}");
            assert_eq!(written, None, "{what}, {name}");
            assert_eq!(f.copies_left(), 0, "{what}, {name}");
        }
    }
}

#[tokio::test]
async fn a_disk_smaller_than_the_image_is_refused() {
    let small = || {
        let mut device = block_device();
        device.size = 4095;
        Ok(device)
    };
    for (name, content) in [
        ("a.img", vec![7; 4096]),
        ("a.img.xz", compressed(&[7; 4096], "xz")),
    ] {
        let f = fixture();
        let (result, written) = f.write(&f.image(name, &content), &[small(), small()]).await;
        let error = result.unwrap_err().to_string();
        assert!(
            error.starts_with("[DEVICE_TOO_SMALL:4096:4095]"),
            "{name}: {error}"
        );
        assert_eq!(written, None);
    }
}

#[tokio::test]
async fn an_image_too_large_is_refused_before_it_is_copied() {
    for (name, content) in [
        ("a.img", vec![7; 4096]),
        ("a.img.xz", compressed(&[7; 4096], "xz")),
    ] {
        let f = fixture();
        let image = f.image(name, &content);
        let error = prepare_image(f.job(&image, Some(profile())), Some(4095))
            .await
            .unwrap_err();
        assert!(
            matches!(&error, PrepError::Image(e) if e.to_string().starts_with("[DEVICE_TOO_SMALL:4096:4095]")),
            "{name}: {error:?}"
        );
        assert!(!f.root.path().join("copies").exists(), "{name}");
    }
}

#[tokio::test]
async fn an_image_that_grew_after_the_first_check_is_not_written() {
    let f = fixture();
    let image = f.image("a.img", &[7; 4096]);
    let scans = Cell::new(0);

    let result = prepare_and_write(
        f.job(&image, None),
        || {
            scans.set(scans.get() + 1);
            if scans.get() == 2 {
                std::fs::write(&image, [7; 8192]).unwrap();
            }
            async {
                let mut device = block_device();
                device.size = 4096;
                Ok(Disk(DiskIdentity::of(&device)))
            }
        },
        |_, _: Disk| async { panic!("an image larger than the disk was written") },
    )
    .await;

    let error = result.unwrap_err().to_string();
    assert!(error.starts_with("[DEVICE_TOO_SMALL:8192:4096]"), "{error}");
}

#[tokio::test]
async fn a_damaged_file_of_the_user_is_refused_and_stays() {
    let f = fixture();
    let image = f.image("mine.img.xz", b"not an xz");

    let (result, written) = f
        .write(&image, &[Ok(block_device()), Ok(block_device())])
        .await;

    let error = result.unwrap_err();
    assert_eq!(error.code(), ErrorCode::ImageDamaged, "{error}");
    assert_eq!(written, None);
    assert!(image.exists());
}

#[tokio::test]
async fn a_cancel_after_the_unpack_stops_before_the_write() {
    let f = fixture();
    let image = f.image("a.img.xz", &compressed(&[7; 4096], "xz"));
    let scans = Cell::new(0);

    let result = prepare_and_write(
        f.job(&image, None),
        || {
            scans.set(scans.get() + 1);
            if scans.get() == 2 {
                f.state.cancel();
            }
            async { Ok(Disk(DiskIdentity::of(&block_device()))) }
        },
        |_, _: Disk| async { panic!("a cancelled flash was written") },
    )
    .await;

    assert_eq!(result, Err(crate::flash::cancelled_err()));
    assert_eq!(scans.get(), 2);
    assert_eq!(f.copies_left(), 0);
}

#[tokio::test]
async fn an_image_that_is_gone_asks_for_another_one() {
    let f = fixture();
    for name in ["a.img", "a.img.xz"] {
        let (result, written) = f
            .write(&f.root.path().join(name), &[Ok(block_device())])
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.code(), ErrorCode::ImageMissing, "{name}: {error}");
        assert_eq!(written, None);
    }
}

#[test]
fn of_the_archives_that_do_not_unpack_only_the_damaged_one_is_deleted() {
    let f = fixture();
    let copies = f.root.path().join("copies");
    let good = compressed(&[7; 4096], "xz");
    let damaged = f.image("damaged.img.xz", &good[..good.len() / 2]);
    let too_large = f.image("large.img.xz", &good);
    let missing = f.root.path().join("missing.img.xz");
    // The system reads no bytes from a folder, as from a disk that fails.
    let unreadable = f.root.path().join("unreadable.img.xz");
    std::fs::create_dir(&unreadable).unwrap();

    for (archive, code, deleted) in [
        (&damaged, ErrorCode::ImageDamaged, true),
        (&missing, ErrorCode::ImageMissing, false),
        (&unreadable, ErrorCode::DecompressFailed, false),
        (
            &too_large,
            ErrorCode::DeviceTooSmall {
                needed: 4096,
                available: 4095,
            },
            false,
        ),
    ] {
        let removed = Cell::new(false);
        let error = unpack_or_discard(archive, &copies, Some(4095), &f.state, |path| {
            assert_eq!(path, archive);
            removed.set(true);
        })
        .unwrap_err()
        .into_flash_error();
        assert_eq!(error.code(), code, "{error}");
        assert_eq!(removed.get(), deleted, "{error}");
    }

    f.state.cancel();
    let cancelled = unpack_or_discard(&damaged, &copies, None, &f.state, |_| {
        panic!("a cancel says nothing about the archive")
    });
    assert_eq!(cancelled.unwrap_err(), PrepError::Cancelled);
}

#[test]
fn the_code_alone_costs_the_file_never_its_words() {
    let costs = |code| costs_the_file(&AppError::new(code, "[IMAGE_DAMAGED] x: [IMAGE_DAMAGED] y"));
    assert!(costs(ErrorCode::ImageDamaged));
    for code in [
        ErrorCode::Unknown,
        ErrorCode::DecompressFailed,
        ErrorCode::ImageMissing,
        ErrorCode::ImageReadFailed,
        ErrorCode::ImageInvalid,
        ErrorCode::ImageNotSaved,
        ErrorCode::NoSpace,
        ErrorCode::Cancelled,
        ErrorCode::QdlCancelled,
        ErrorCode::QdlError,
        ErrorCode::DeviceTooSmall {
            needed: 2,
            available: 1,
        },
    ] {
        assert!(!costs(code), "{code:?}");
    }
}
