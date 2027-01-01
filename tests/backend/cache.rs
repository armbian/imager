// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::config::cache::STALE_TEMP_SECS;
use crate::utils::test_files::set_modified;
use std::time::Duration;

struct Fixture {
    _root: tempfile::TempDir,
    images: PathBuf,
    assets: PathBuf,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let images = root.path().join("images");
    let assets = root.path().join("assets");
    fs::create_dir_all(&images).unwrap();
    fs::create_dir_all(assets.join("boards")).unwrap();
    Fixture {
        _root: root,
        images,
        assets,
    }
}

fn write_aged(path: &Path, len: usize, age_secs: u64) {
    fs::write(path, vec![0u8; len]).unwrap();
    let mtime = SystemTime::now() - Duration::from_secs(age_secs);
    set_modified(path, mtime);
}

#[test]
fn a_lookup_drops_an_empty_entry_as_a_miss() {
    let f = fixture();
    fs::write(f.images.join("empty.img"), b"").unwrap();
    fs::write(f.images.join("full.img"), [1u8; 64]).unwrap();

    assert_eq!(get_cached_image_internal(&f.images, "empty.img"), None);
    assert!(!f.images.join("empty.img").exists());
    assert_eq!(
        get_cached_image_internal(&f.images, "full.img"),
        Some(f.images.join("full.img"))
    );
    assert_eq!(get_cached_image_internal(&f.images, "missing.img"), None);
}

#[test]
fn the_compressed_file_wins_and_an_old_unpacked_one_still_counts() {
    let (archive, image, cut) = ("a.img.xz", "a.img", "a.img.xz.downloading");
    for (there, found) in [
        (&[archive, image][..], Some(archive)),
        (&[archive], Some(archive)),
        (&[image], Some(image)),
        (&[image, cut], None),
        (&[archive, image, cut], Some(archive)),
        (&[], None),
    ] {
        let f = fixture();
        for name in there {
            fs::write(f.images.join(name), [1u8; 64]).unwrap();
        }
        assert_eq!(
            get_cached_image_internal(&f.images, archive),
            found.map(|name| f.images.join(name)),
            "{there:?}"
        );
    }
}

#[test]
fn an_unpacked_board_archive_and_an_iso_are_found_too() {
    let f = fixture();
    for name in ["board.tar", "live.iso"] {
        fs::write(f.images.join(name), [1u8; 64]).unwrap();
    }
    assert!(get_cached_image_internal(&f.images, "board.tar.xz").is_some());
    assert!(get_cached_image_internal(&f.images, "live.iso").is_some());
    assert!(get_cached_image_internal(&f.images, "...xz").is_none());
}

#[test]
fn an_image_that_is_used_counts_as_recent() {
    let f = fixture();
    let used = f.images.join("used.img");
    write_aged(&used, 64, 3600);

    get_cached_image_internal(&f.images, "used.img").unwrap();

    let age = fs::metadata(&used).unwrap().modified().unwrap().elapsed();
    assert!(age.unwrap_or_default() < Duration::from_secs(30));
    assert_eq!(fs::read(&used).unwrap(), [0u8; 64]);
}

#[test]
fn the_list_hides_empty_entries_without_deleting_them() {
    let f = fixture();
    fs::write(f.images.join("empty.img"), b"").unwrap();
    fs::write(f.images.join("full.img"), [1u8; 64]).unwrap();

    let names: Vec<_> = list_cached_images_internal(&f.images)
        .unwrap()
        .into_iter()
        .map(|i| i.filename)
        .collect();

    assert_eq!(names, ["full.img"]);
    assert!(f.images.join("empty.img").exists());
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_download_in_progress_is_not_listed() {
    let f = fixture();
    for name in ["a.img", "b.iso.downloading", "c.img.xz.4242.downloading"] {
        fs::write(f.images.join(name), [1u8; 64]).unwrap();
    }
    let listed = list_cached_images_internal(&f.images).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].filename, "a.img");
}

#[test]
fn an_image_beside_its_own_archive_is_never_used() {
    let f = fixture();
    fs::write(f.images.join("cut.img"), [1u8; 64]).unwrap();
    fs::write(f.images.join("cut.img.xz.downloading"), [1u8; 64]).unwrap();

    assert_eq!(get_cached_image_internal(&f.images, "cut.img"), None);
    assert!(list_cached_images_internal(&f.images).unwrap().is_empty());
}

#[test]
fn only_a_cut_image_is_removed_before_its_download() {
    let f = fixture();
    let (cut, whole) = (f.images.join("cut.img"), f.images.join("whole.img"));
    for path in [&cut, &whole] {
        fs::write(path, [1u8; 64]).unwrap();
    }
    fs::write(f.images.join("cut.img.xz.downloading"), [1u8; 64]).unwrap();

    for name in [
        "cut.img.xz",
        "cut.img.xz",
        "whole.img.xz",
        "live.iso",
        "...xz",
    ] {
        assert_eq!(remove_cut_image(&f.images, name), Ok(()), "{name}");
    }
    assert!(!cut.exists());
    assert!(whole.exists());

    fs::create_dir(&cut).unwrap();
    let error = remove_cut_image(&f.images, "cut.img.xz").unwrap_err();
    assert_eq!(error.code(), ErrorCode::ImageNotSaved, "{error}");
}

#[test]
fn a_partial_name_carries_the_file_and_its_process() {
    let ours = partial_name("a.img.xz");
    assert_eq!(
        split_partial(&ours),
        Some(("a.img.xz", Some(std::process::id())))
    );
    assert_ne!(ours, "a.img.xz.downloading", "the mark of a cut image");
    for (name, expected) in [
        ("a.img.xz.downloading", Some(("a.img.xz", None))),
        ("a_26.11.3.iso.downloading", Some(("a_26.11.3.iso", None))),
        ("a.img.xz", None),
    ] {
        assert_eq!(split_partial(name), expected);
    }
}

#[test]
fn only_a_damaged_archive_of_the_cache_is_removed() {
    let f = fixture();
    let mine = f._root.path().join("mine.img.xz");
    let nested = f.images.join("sub").join("deep.img.xz");
    fs::create_dir(f.images.join("sub")).unwrap();
    let raw = f.images.join("raw.img");
    let archive = f.images.join("a.img.xz");
    for path in [&mine, &nested, &raw, &archive] {
        fs::write(path, b"x").unwrap();
    }
    #[cfg(unix)]
    let link = {
        let link = f.images.join("link.img.xz");
        std::os::unix::fs::symlink(&mine, &link).unwrap();
        link
    };

    for path in [&mine, &nested, &raw, &f.images.join("missing.img.xz")] {
        remove_damaged_archive_internal(&f.images, path);
    }
    #[cfg(unix)]
    {
        remove_damaged_archive_internal(&f.images, &link);
        assert!(link.exists());
    }
    assert!(mine.exists() && nested.exists() && raw.exists() && archive.exists());

    remove_damaged_archive_internal(&f.images, &f.images.join("sub").join("..").join("a.img.xz"));
    assert!(!archive.exists());
}

#[test]
fn a_download_of_another_open_copy_is_left_alone() {
    let f = fixture();
    // The process that started this test is alive for as long as it runs.
    #[cfg(unix)]
    let other = std::os::unix::process::parent_id();
    #[cfg(windows)]
    let other = 4;
    let theirs = format!("a.img.xz.{other}{DOWNLOAD_SUFFIX}");
    let dead = format!("b.img.xz.{}{DOWNLOAD_SUFFIX}", i32::MAX);
    let old = STALE_TEMP_SECS + 60;
    for name in [&theirs, &partial_name("c.img.xz")] {
        write_aged(&f.images.join(name), 10, old);
    }
    write_aged(&f.images.join(&dead), 10, 1);

    sweep_cut_downloads_internal(&f.images);
    assert!(!f.images.join(&dead).exists(), "its process is gone");
    assert_eq!(names_in(&f.images).len(), 2);

    evict_to_size_internal(&f.images, &f.assets, 0).unwrap();
    assert_eq!(names_in(&f.images), [theirs.as_str()]);
    clear_cache_internal(&f.images, &f.assets).unwrap();
    assert_eq!(names_in(&f.images), [theirs]);
}

#[test]
fn an_archive_stays_while_the_image_it_marks_as_cut_is_there() {
    let f = fixture();
    let archive = "cut.img.xz.downloading";
    assert!(is_leftover(&f.images, archive, None));
    assert!(!is_leftover(&f.images, archive, Some(SystemTime::now())));

    fs::write(f.images.join("cut.img"), [1u8; 64]).unwrap();
    assert!(!is_leftover(&f.images, archive, None));
    assert!(!is_leftover(&f.images, "whole.img", None));
}

#[test]
fn the_sweep_drops_cut_images_and_old_downloads_only() {
    let f = fixture();
    let old = STALE_TEMP_SECS + 60;
    write_aged(&f.images.join("whole.img"), 10, old);
    write_aged(&f.images.join("cut.img"), 10, 1);
    write_aged(&f.images.join("cut.img.xz.downloading"), 10, 1);
    write_aged(&f.images.join("old.iso.downloading"), 10, old);

    sweep_cut_downloads_internal(&f.images);

    // The fresh archive stays: another window of the app could be downloading it.
    assert_eq!(names_in(&f.images), ["cut.img.xz.downloading", "whole.img"]);
    sweep_cut_downloads_internal(&f.images.join("missing"));
}

#[test]
fn size_sums_images_and_nested_assets() {
    let f = fixture();
    fs::write(f.images.join("a.img.xz"), vec![0u8; 100]).unwrap();
    fs::write(f.images.join("b.img.xz"), vec![0u8; 50]).unwrap();
    fs::write(f.assets.join("boards").join("rock-5b.png"), vec![0u8; 7]).unwrap();
    assert_eq!(calculate_cache_size_internal(&f.images, &f.assets), Ok(157));
}

#[test]
fn size_of_missing_dirs_is_zero() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("missing");
    assert_eq!(calculate_cache_size_internal(&missing, &missing), Ok(0));
}

#[test]
fn files_by_age_are_oldest_first_and_skip_dirs() {
    let f = fixture();
    write_aged(&f.images.join("new.img.xz"), 1, 10);
    write_aged(&f.images.join("old.img.xz"), 2, 300);
    write_aged(&f.images.join("mid.img.xz"), 3, 100);
    fs::create_dir(f.images.join("subdir")).unwrap();

    let names: Vec<_> = get_cached_files_by_age_internal(&f.images)
        .unwrap()
        .into_iter()
        .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["old.img.xz", "mid.img.xz", "new.img.xz"]);
}

#[test]
fn files_by_age_of_missing_dir_is_empty() {
    let root = tempfile::tempdir().unwrap();
    let entries = get_cached_files_by_age_internal(&root.path().join("missing")).unwrap();
    assert!(entries.is_empty());
}

#[test]
fn eviction_drops_oldest_images_until_under_the_limit() {
    let f = fixture();
    write_aged(&f.images.join("old.img.xz"), 100, 300);
    write_aged(&f.images.join("mid.img.xz"), 100, 200);
    write_aged(&f.images.join("new.img.xz"), 100, 10);
    fs::write(f.assets.join("boards").join("x.png"), vec![0u8; 50]).unwrap();

    evict_to_size_internal(&f.images, &f.assets, 200).unwrap();

    assert!(!f.images.join("old.img.xz").exists());
    assert!(!f.images.join("mid.img.xz").exists());
    assert!(f.images.join("new.img.xz").exists());
    assert!(f.assets.join("boards").join("x.png").exists());
}

#[test]
fn clear_removes_files_but_keeps_the_dirs() {
    let f = fixture();
    fs::write(f.images.join("a.img.xz"), b"img").unwrap();
    fs::write(f.images.join("b.img.xz.downloading"), b"part").unwrap();
    fs::write(f.assets.join("boards").join("rock-5b.png"), b"png").unwrap();

    clear_cache_internal(&f.images, &f.assets).unwrap();

    assert!(f.images.is_dir());
    assert!(f.assets.is_dir());
    assert_eq!(fs::read_dir(&f.images).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&f.assets).unwrap().count(), 0);
}

#[test]
fn a_folder_that_cannot_be_read_says_so() {
    let root = tempfile::tempdir().unwrap();
    let not_a_dir = root.path().join("images");
    fs::write(&not_a_dir, b"x").unwrap();

    let listed = list_cached_images_internal(&not_a_dir).unwrap_err();
    let by_age = get_cached_files_by_age_internal(&not_a_dir).unwrap_err();

    for error in [listed, by_age] {
        assert_eq!(error.code(), ErrorCode::CacheUnreadable, "{error}");
    }
}

#[test]
fn ufs_purge_runs_once_and_spares_other_images() {
    let f = fixture();
    let ufs = "Armbian-unofficial_26.08.0-trunk_Radxa-dragon-q6a_resolute_edge_7.1.3_gnome-ufs_desktop.img";
    let sd =
        "Armbian-unofficial_26.08.0-trunk_Radxa-dragon-q6a_resolute_edge_7.1.3_gnome_desktop.img";
    let marker = f._root.path().join(UFS_PRESET_PURGE_MARKER);
    let kernel_ufs = "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-ufs_minimal.img";
    let partial = format!("{kernel_ufs}.xz{DOWNLOAD_SUFFIX}");
    for name in [ufs, sd, kernel_ufs, partial.as_str()] {
        fs::write(f.images.join(name), b"x").unwrap();
    }

    assert_eq!(purge_tainted_ufs_images_internal(&f.images, &marker), 2);
    assert!(!f.images.join(ufs).exists());
    assert!(!f.images.join(kernel_ufs).exists());
    assert!(f.images.join(sd).exists());
    assert!(f.images.join(&partial).exists());
    assert!(marker.exists());

    fs::write(f.images.join(ufs), b"x").unwrap();
    assert_eq!(purge_tainted_ufs_images_internal(&f.images, &marker), 0);
    assert!(f.images.join(ufs).exists());
}

#[test]
fn ufs_purge_of_unreadable_dir_leaves_no_marker() {
    let root = tempfile::tempdir().unwrap();
    let not_a_dir = root.path().join("images");
    fs::write(&not_a_dir, b"x").unwrap();
    let marker = root.path().join(UFS_PRESET_PURGE_MARKER);
    assert_eq!(purge_tainted_ufs_images_internal(&not_a_dir, &marker), 0);
    assert!(!marker.exists());
}

#[test]
fn ufs_purge_of_missing_dir_still_marks_done() {
    let root = tempfile::tempdir().unwrap();
    let marker = root.path().join(UFS_PRESET_PURGE_MARKER);
    assert_eq!(
        purge_tainted_ufs_images_internal(&root.path().join("images"), &marker),
        0
    );
    assert!(marker.exists());
}

#[test]
fn clear_of_missing_dirs_is_ok() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("missing");
    assert!(clear_cache_internal(&missing, &missing).is_ok());
    assert!(!missing.exists());
}
