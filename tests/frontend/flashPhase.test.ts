// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { DownloadProgress, FlashProgress } from '../../src/types';
import { NEW_DOWNLOAD, beginRun, watchDownload, watchRun, type PhaseLook, type RunLook } from '../../src/utils/flashPhase';

const TOTAL = 1000;
const POLL_MS = 250;

const idle: FlashProgress = {
  session: 2,
  total_bytes: 0,
  written_bytes: 0,
  verified_bytes: 0,
  is_verifying: false,
  is_qdl_mode: false,
  qdl_stage: null,
  partitions_total: 0,
  partitions_written: 0,
  prep_stage: null,
};
const opened: FlashProgress = { ...idle, total_bytes: TOTAL };
const wrote = (written_bytes: number): FlashProgress => ({ ...opened, written_bytes });
const checked = (verified_bytes: number): FlashProgress => ({ ...wrote(TOTAL), is_verifying: true, verified_bytes });
const board = (qdl_stage: string, written_bytes = 0): FlashProgress => ({ ...wrote(written_bytes), is_qdl_mode: true, qdl_stage });

const said = ({ phase, percent }: PhaseLook) => (percent === null ? phase : `${phase} ${percent}`);

/** What the page says after each answer */
function follow(first: RunLook, answers: FlashProgress[]) {
  let look = first;
  return answers.map((prog, index) => said((look = watchRun(look, prog, index * POLL_MS))));
}

test('a compressed image is prepared, written and checked, each from its own zero', () => {
  deepStrictEqual(
    follow(beginRun('prepare', false), [{ ...idle, prep_stage: 'decompressing' }, { ...idle, prep_stage: 'applying_profile' }, idle, opened, wrote(10), wrote(700), checked(0), checked(400), checked(TOTAL)]),
    ['prepare', 'prepare', 'prepare', 'prepare', 'write 1', 'write 70', 'verify 0', 'verify 40', 'verify 100'],
  );
});

test('an image that needs nothing starts from the write, at zero while Linux asks for the password', () => {
  deepStrictEqual(follow(beginRun('write', false), [idle, opened, opened, wrote(200)]), ['write', 'write 0', 'write 0', 'write 20']);
});

test('a board prepares until its first partition, and its restart changes nothing', () => {
  const steps = [idle, { ...idle, prep_stage: 'extracting' } as const, board('connecting'), board('sahara'), board('configuring'), board('provisioning', 300)];
  deepStrictEqual(follow(beginRun('prepare', true), steps), steps.map(() => 'prepare'));
  deepStrictEqual(
    follow(beginRun('prepare', true), [board('sahara'), board('firehose'), board('partition:boot', 400), board('patching', TOTAL), board('resetting', TOTAL), board('complete', TOTAL)]),
    ['prepare', 'write 0', 'write 40', 'write 100', 'write 100', 'write 100'],
  );
});

test('the percentage never goes back within a phase, and is unknown without a total', () => {
  deepStrictEqual(follow(beginRun('write', false), [wrote(500), wrote(300), { ...wrote(300), total_bytes: 0 }]), ['write 50', 'write 50', 'write']);
});

test('the time of a phase starts with it', () => {
  let look = beginRun('write', false);
  for (let second = 1; second <= 8; second++) look = watchRun(look, wrote(second * 10), second * 1000);
  deepStrictEqual(look.time.shown, { kind: 'minutes', count: 2 });
  deepStrictEqual(watchRun(look, checked(10), 9000).time.shown, { kind: 'unknown' });
});

const loaded = (downloaded_bytes: number, is_verifying_sha = false): DownloadProgress => ({ total_bytes: TOTAL, downloaded_bytes, is_verifying_sha });

test('once the checksum has started the bytes of the download do not come back', () => {
  let look = NEW_DOWNLOAD;
  const pages = [loaded(0), loaded(250), loaded(TOTAL), loaded(TOTAL, true), loaded(TOTAL)].map((prog, index) => said((look = watchDownload(look, prog, index * POLL_MS))));
  deepStrictEqual(pages, ['download', 'download 25', 'download 100', 'download', 'download']);
});

test('a cached image has nothing to show, and a size the server does not give leaves the percentage out', () => {
  strictEqual(watchDownload(NEW_DOWNLOAD, loaded(0), 0), NEW_DOWNLOAD);
  strictEqual(said(watchDownload(NEW_DOWNLOAD, { ...loaded(250), total_bytes: 0 }, 0)), 'download');
});
