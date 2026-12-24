// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Windows flash: volume locks and device writer.

mod volumes;
mod writer;

pub use writer::flash_image;
