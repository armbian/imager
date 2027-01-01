// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Linux-specific flash implementation. Uses UDisks2 (polkit) for device
//! access, opening it directly only when UDisks2 could not be asked.

mod privileges;
mod writer;

pub use privileges::request_authorization;
pub use writer::flash_image;
