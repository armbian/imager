// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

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
fn an_emmc_archive_stays_one_file_and_marks_no_boot_lun() {
    let layout = arduino_layout("emmc", "../disk-sdcard.img.root");
    let other =
        r#"<data><program label="xbl_a" filename="absent" num_partition_sectors="1"/></data>"#;
    fs::write(layout.flash_dir.join("rawprogram1.xml"), other).unwrap();
    let program = TarProgram::read(&layout.flash_dir, &layout.root).unwrap();
    assert_eq!(program.storage, QdlStorage::Emmc);
    assert_eq!(program.entries.len(), 1);
    assert_eq!(program.boot_lun(), None);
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
