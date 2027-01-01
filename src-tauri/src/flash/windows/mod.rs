// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Windows flash: read-only partitions, volume locks and device writer.

mod partitions;
mod volumes;
mod writer;

pub use writer::flash_image;
