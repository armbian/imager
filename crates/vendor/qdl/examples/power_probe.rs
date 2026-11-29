// SPDX-License-Identifier: BSD-3-Clause

use std::io::{self, BufRead, Read, Write};

use qdl::firehose_reset;
use qdl::types::{FirehoseConfiguration, FirehoseResetMode, QdlChan};

struct Script<'a> {
    replies: &'a [u8],
    power_count: usize,
    configuration: FirehoseConfiguration,
}

impl BufRead for Script<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.replies.is_empty() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(self.replies)
    }

    fn consume(&mut self, amount: usize) {
        self.replies = &self.replies[amount..];
    }
}

impl Read for Script<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.replies.read(buf)
    }
}

impl Write for Script<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.windows(b"<power".len()).any(|w| w == b"<power") {
            self.power_count += 1;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl QdlChan for Script<'_> {
    fn fh_config(&self) -> &FirehoseConfiguration {
        &self.configuration
    }

    fn mut_fh_config(&mut self) -> &mut FirehoseConfiguration {
        &mut self.configuration
    }
}

fn main() -> std::process::ExitCode {
    let scripts: [(_, &[_], _); 3] = [
        ("ACK", br#"<data><response value="ACK" /></data>"#, true),
        ("NAK", br#"<data><response value="NAK" /></data><data><response value="NAK" /></data>"#, false),
        ("AttemptRestart", br#"<data><response AttemptRestart="1" /></data><data><response AttemptRestart="1" /></data>"#, false),
    ];
    let mut passed = true;
    for (label, replies, expected_ok) in scripts {
        let mut script = Script {
            replies,
            power_count: 0,
            configuration: FirehoseConfiguration::default(),
        };
        let result = firehose_reset(&mut script, &FirehoseResetMode::Reset, 0);
        println!(
            "{label}: power_count={}, ok={}",
            script.power_count,
            result.is_ok()
        );
        passed &= script.power_count == 1 && result.is_ok() == expected_ok;
    }
    if passed {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
