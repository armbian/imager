// SPDX-License-Identifier: GPL-2.0-or-later

import * as assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { setImmediate } from 'node:timers/promises';
import { test, type TestContext } from 'node:test';
import * as React from 'react';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { POLLING, QDL_STAGE } from '../src/config';
import type { useFlashOperation } from '../src/hooks/useFlashOperation';
import type { BlockDevice, BlockFlashResult, FlashProgress, ImageInfo } from '../src/types';

const customImage: ImageInfo = {
  release: '', distro_release: '', kernel_branch: '', kernel_version: '', image_variant: '',
  preinstalled_application: '', promoted: false, file_url: '/source.img', direct_url: '',
  sha_url: null, file_size: 1024, stability: '', format: 'sd', companions: [], display_variants: [],
  is_custom: true, custom_path: '/source.img',
};
const remoteImage: ImageInfo = {
  ...customImage, is_custom: false, custom_path: undefined,
  direct_url: 'https://example.invalid/source.img.xz', sha_url: 'https://example.invalid/source.img.xz.sha',
};
const block: BlockDevice = {
  path: '/test/disk', name: 'Mock target', size: 4096, size_formatted: '', model: '',
  is_removable: true, is_system: false,
};
const edl: BlockDevice = { ...block, path: 'qdl://test/1', size: 0 };
const flashProgress: FlashProgress = {
  total_bytes: 0, written_bytes: 0, verified_bytes: 0, is_verifying: false, progress_percent: 0,
  is_qdl_mode: false, qdl_stage: null, partitions_total: 0, partitions_written: 0,
  prep_stage: null, is_waiting: false, is_finalizing: false, error: null,
};
const ok: BlockFlashResult = { warning: null };

type IpcArgs = Record<string, unknown>;

function deferred<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((onResolve, onReject) => {
    resolve = onResolve;
    reject = onReject;
  });
  return { promise, resolve, reject };
}

const requireModule = createRequire(__filename);
const translationPath = requireModule.resolve('react-i18next');
requireModule('react-i18next');
const translationModule = requireModule.cache[translationPath]!;
const translationExports: unknown = translationModule.exports;
translationModule.exports = { useTranslation: () => ({ t: (key: string) => key }) };
const flashHook = requireModule('../src/hooks/useFlashOperation') as { useFlashOperation: typeof useFlashOperation };
translationModule.exports = translationExports;

// Exercise the real hook and wrappers with a minimal React scheduler and deferred IPC.
function screen(t: TestContext, image = customImage, device = block) {
  const state: unknown[] = [];
  const effects: { deps?: React.DependencyList; setup: React.EffectCallback; dispose?: void | (() => void) }[] = [];
  const pendingEffects: number[] = [];
  const timers = new Map<number, { callback: () => void; interval: number }>();
  const storage = new Map<string, string>();
  const replies = new Map<string, (args: IpcArgs) => unknown>();
  const calls: { cmd: string; args: IpcArgs }[] = [];
  let cursor = 0;
  let dirty = false;
  let mounted = true;
  let lateUpdates = 0;
  let nextTimer = 0;
  let backs = 0;
  let completions = 0;

  t.mock.method(React, 'useState', <S>(initial: S | (() => S)) => {
    const i = cursor++;
    if (!(i in state)) state[i] = typeof initial === 'function' ? (initial as () => S)() : initial;
    return [state[i] as S, (next: React.SetStateAction<S>) => {
      if (!mounted) lateUpdates++;
      const value = typeof next === 'function' ? (next as (previous: S) => S)(state[i] as S) : next;
      dirty ||= !Object.is(state[i], value);
      state[i] = value;
    }];
  });
  t.mock.method(React, 'useRef', <T>(initial: T) => {
    const i = cursor++;
    return state[i] ??= { current: initial };
  });
  t.mock.method(React, 'useEffect', (setup: React.EffectCallback, deps?: React.DependencyList) => {
    const i = cursor++;
    const previous = effects[i];
    if (!deps || !previous?.deps || deps.some((dep, j) => !Object.is(dep, previous.deps?.[j]))) {
      pendingEffects.push(i);
    }
    effects[i] = { deps, setup, dispose: previous?.dispose };
  });
  t.mock.method(React, 'useEffectEvent', <A extends unknown[], R>(callback: (...args: A) => R) => {
    const i = cursor++;
    state[i] = callback;
    return (...args: A) => (state[i] as (...values: A) => R)(...args);
  });
  t.mock.method(React, 'useCallback', (callback: unknown) => callback);

  const clearTimer = (id: number) => timers.delete(id);
  const windowDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'window');
  const storageDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'sessionStorage');
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {
    setInterval(callback: () => void, interval: number) {
      const id = ++nextTimer;
      timers.set(id, { callback, interval });
      return id;
    },
    clearInterval: clearTimer,
  } });
  Object.defineProperty(globalThis, 'sessionStorage', { configurable: true, value: {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  } });
  t.mock.method(globalThis, 'clearInterval', (id: number) => clearTimer(id));
  t.after(() => {
    if (mounted) unmount();
    clearMocks();
    if (windowDescriptor) Object.defineProperty(globalThis, 'window', windowDescriptor);
    else Reflect.deleteProperty(globalThis, 'window');
    if (storageDescriptor) Object.defineProperty(globalThis, 'sessionStorage', storageDescriptor);
    else Reflect.deleteProperty(globalThis, 'sessionStorage');
  });

  mockIPC((cmd, args) => {
    const payload = (args ?? {}) as IpcArgs;
    calls.push({ cmd, args: payload });
    const reply = replies.get(cmd);
    if (reply) return reply(payload);
    switch (cmd) {
      case 'plugin:store|load': return 1;
      case 'plugin:store|get': return [false, true];
      case 'request_write_authorization': return true;
      case 'check_needs_decompression': return false;
      case 'get_block_devices': return [block];
      case 'get_qdl_devices': return [{ path: edl.path, bus_id: 'test', device_address: 1 }];
      case 'get_flash_progress': return flashProgress;
      case 'list_cached_images': return [];
      case 'cancel_operation':
      case 'cleanup_failed_download':
      case 'delete_decompressed_custom_image':
      case 'delete_downloaded_image': return undefined;
      default: assert.fail(`Unexpected IPC: ${cmd}`);
    }
  });

  const props: Parameters<typeof useFlashOperation>[0] = {
    image, device, onBack: () => { backs++; }, onComplete: () => { completions++; },
  };
  function Render() {
    cursor = 0;
    dirty = false;
    const result = flashHook.useFlashOperation(props);
    for (const i of pendingEffects.splice(0)) {
      effects[i].dispose?.();
      effects[i].dispose = effects[i].setup();
    }
    return result;
  }

  async function idle() {
    await setImmediate();
    while (mounted && dirty) {
      view = Render();
      await setImmediate();
    }
  }

  function unmount() {
    for (const effect of effects) effect?.dispose?.();
    mounted = false;
  }

  let view = Render();
  return {
    get ui() { return view; },
    get backs() { return backs; },
    get completions() { return completions; },
    get lateUpdates() { return lateUpdates; },
    args: (cmd: string) => calls.filter((call) => call.cmd === cmd).map((call) => call.args),
    on: (cmd: string, reply: (args: IpcArgs) => unknown) => replies.set(cmd, reply),
    setProfile(autoconfig: typeof props.autoconfig) {
      props.autoconfig = autoconfig;
      view = Render();
    },
    async tick(interval: number) {
      for (const timer of [...timers.values()]) if (timer.interval === interval) timer.callback();
      await idle();
    },
    replayEffects() {
      for (const effect of effects) effect?.dispose?.();
      for (const effect of effects) if (effect) effect.dispose = effect.setup();
    },
    idle,
    unmount,
  };
}

test('late Cancel ACK cannot leave a completed flash or drop its GPT caveat', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const cancel = deferred<void>();
  ui.on('flash_image', () => write.promise);
  ui.on('cancel_operation', () => cancel.promise);
  ui.on('get_flash_progress', ({ operationId }) => ({
    ...flashProgress, is_finalizing: true, warning: operationId ? null : '[GPT_RELOCATE_SKIPPED] Test',
  }));
  ui.replayEffects();
  await ui.idle();
  assert.equal(ui.args('request_write_authorization').length, 1);
  const pendingCancel = ui.ui.handleCancel();
  await ui.tick(POLLING.FLASH_PROGRESS);
  assert.equal(ui.ui.stage, 'finalizing');
  write.resolve({ warning: 'GPT_RELOCATE_SKIPPED' });
  await ui.idle();
  cancel.resolve();
  await pendingCancel;
  await ui.idle();

  assert.equal(ui.backs, 0);
  assert.equal(ui.ui.stage, 'complete');
  assert.equal(ui.ui.warning, 'flash.successHintGptSkipped');
  const [{ operationId }] = ui.args('flash_image');
  assert.equal(typeof operationId, 'string');
  assert.deepEqual(ui.args('cancel_operation'), [{ operationId }]);
  assert.deepEqual(ui.args('get_flash_progress'), [{ operationId }]);
});

test('a GPT terminal error that quotes cancellation wins over a late Cancel ACK', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const cancel = deferred<void>();
  ui.on('flash_image', () => write.promise);
  ui.on('cancel_operation', () => cancel.promise);
  await ui.idle();
  const pendingCancel = ui.ui.handleCancel();
  write.reject('[GPT_RELOCATE_FAILED] after [CANCELLED] Verification cancelled');
  await ui.idle();
  cancel.resolve();
  await pendingCancel;
  await ui.idle();

  assert.equal(ui.backs, 0);
  assert.equal(ui.ui.stage, 'error');
  assert.equal(ui.ui.error, 'error.gptRelocateFailed');
});

for (const verify of [true, false]) {
  test(`cancelled ${verify ? 'verification completes with a caveat' : 'block write returns Back once after cleanup'}`, async (t) => {
    const ui = screen(t);
    const write = deferred<BlockFlashResult>();
    const cancel = deferred<void>();
    const cleanup = deferred<void>();
    ui.on('flash_image', () => write.promise);
    ui.on('cancel_operation', () => cancel.promise);
    ui.on('delete_decompressed_custom_image', () => cleanup.promise);
    await ui.idle();
    const pendingCancel = ui.ui.handleCancel();
    await ui.ui.handleCancel();
    write.reject(verify ? '[CANCELLED] Verification cancelled' : '[CANCELLED] Flash cancelled');
    await ui.idle();
    assert.equal(ui.backs, 0);
    cancel.resolve();
    await ui.idle();
    assert.equal(ui.backs, 0);
    cleanup.resolve();
    await pendingCancel;
    await ui.idle();
    assert.equal(ui.args('cancel_operation').length, 1);
    assert.equal(ui.backs, verify ? 0 : 1);
    if (verify) {
      assert.equal(ui.ui.stage, 'complete');
      assert.equal(ui.ui.verifyAborted, true);
      assert.equal(ui.ui.warning, null);
    }
  });
}

test('an accepted block write cancellation cannot leave twice when its ACK is last', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const cancel = deferred<void>();
  ui.on('flash_image', () => write.promise);
  ui.on('cancel_operation', () => cancel.promise);
  await ui.idle();
  const pendingCancel = ui.ui.handleCancel();
  write.reject('[CANCELLED] Flash cancelled');
  await ui.idle();
  cancel.resolve();
  await pendingCancel;
  await ui.idle();
  assert.equal(ui.backs, 1);
});

test('disconnect cannot be replaced by a late finalizing poll, and Retry drains the previous token', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const nextWrite = deferred<BlockFlashResult>();
  const cancel = deferred<void>();
  const poll = deferred<FlashProgress>();
  ui.on('flash_image', () => write.promise);
  ui.on('cancel_operation', () => cancel.promise);
  ui.on('get_flash_progress', () => poll.promise);
  await ui.idle();
  await ui.tick(POLLING.FLASH_PROGRESS);
  ui.on('get_block_devices', () => []);
  await ui.tick(POLLING.DEVICE_CHECK);
  assert.equal(ui.ui.error, 'error.deviceDisconnected');
  const retry = ui.ui.handleRetry();
  await ui.ui.handleRetry();
  poll.resolve({ ...flashProgress, is_finalizing: true });
  await ui.idle();
  assert.equal(ui.ui.stage, 'error');
  write.reject('[WRITE_FAILED:512] precision wins');
  await ui.idle();
  assert.equal(ui.ui.stage, 'error');
  assert.equal(ui.ui.error, 'error.writeFailed');
  assert.equal(ui.args('flash_image').length, 1);

  ui.on('get_block_devices', () => [block]);
  ui.on('flash_image', () => nextWrite.promise);
  cancel.resolve();
  await ui.idle();
  const [previous, next] = ui.args('flash_image');
  assert.ok(next.operationId);
  assert.notEqual(previous.operationId, next.operationId);
  assert.deepEqual(ui.args('cancel_operation'), [{ operationId: previous.operationId }]);
  assert.equal(ui.ui.stage, 'flashing');
  nextWrite.resolve(ok);
  await retry;
  await ui.idle();
  assert.equal(ui.ui.stage, 'complete');
});

for (const ackFirst of [false, true]) {
  test(`block success after a missing-target probe wins ${ackFirst ? 'after' : 'before'} Cancel ACK without retrying`, async (t) => {
    const ui = screen(t);
    const write = deferred<BlockFlashResult>();
    const cancel = deferred<void>();
    const cleanup = deferred<void>();
    ui.on('flash_image', () => write.promise);
    ui.on('cancel_operation', () => cancel.promise);
    ui.on('delete_decompressed_custom_image', () => cleanup.promise);
    await ui.idle();
    ui.on('get_block_devices', () => []);
    await ui.tick(POLLING.DEVICE_CHECK);
    assert.equal(ui.ui.error, 'error.deviceDisconnected');
    assert.deepEqual(ui.args('cancel_operation'), [{ operationId: ui.args('flash_image')[0].operationId }]);
    const retry = ui.ui.handleRetry();
    await ui.ui.handleRetry();
    if (ackFirst) {
      cancel.resolve();
      await ui.idle();
      assert.equal(ui.ui.stage, 'error');
    }

    write.resolve({ warning: 'GPT_RELOCATE_SKIPPED' });
    await ui.idle();
    assert.equal(ui.ui.stage, 'complete');
    assert.equal(ui.ui.error, null);
    assert.equal(ui.ui.warning, 'flash.successHintGptSkipped');
    assert.equal(ui.ui.actionPending, true);
    if (!ackFirst) cancel.resolve();
    await ui.idle();
    assert.equal(ui.ui.actionPending, true);
    assert.equal(ui.backs, 0);
    cleanup.resolve();
    await retry;
    await ui.idle();
    assert.equal(ui.ui.actionPending, false);
    assert.equal(ui.args('flash_image').length, 1);
    assert.equal(ui.args('delete_decompressed_custom_image').length, 1);
    assert.equal(ui.ui.warning, 'flash.successHintGptSkipped');
    await Promise.all([ui.ui.handleComplete(), ui.ui.handleComplete()]);
    assert.equal(ui.completions, 1);
  });
}

test('Back after a missing-target probe waits for the invoke and Cancel ACK without publishing late success', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const cancel = deferred<void>();
  ui.on('flash_image', () => write.promise);
  ui.on('cancel_operation', () => cancel.promise);
  await ui.idle();
  ui.on('get_block_devices', () => []);
  await ui.tick(POLLING.DEVICE_CHECK);
  const back = ui.ui.handleBack();
  await ui.ui.handleBack();
  write.resolve({ warning: 'GPT_RELOCATE_SKIPPED' });
  await ui.idle();
  assert.equal(ui.backs, 0);
  assert.equal(ui.ui.stage, 'error');
  assert.equal(ui.ui.warning, null);
  cancel.resolve();
  await back;
  assert.equal(ui.backs, 1);
  assert.equal(ui.args('delete_decompressed_custom_image').length, 1);
});

test('a cancelled block invoke after a missing-target probe keeps the disconnect error', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  ui.on('flash_image', () => write.promise);
  await ui.idle();
  ui.on('get_block_devices', () => []);
  await ui.tick(POLLING.DEVICE_CHECK);
  write.reject('[CANCELLED] Verification cancelled');
  await ui.idle();
  assert.equal(ui.ui.stage, 'error');
  assert.equal(ui.ui.error, 'error.deviceDisconnected');
  assert.equal(ui.ui.verifyAborted, false);
  assert.equal(ui.backs, 0);
});

for (const sha of [true, false]) {
  test(`disconnect blocks late ${sha ? 'SHA continuation' : 'download'} and drains cleanup before Retry`, async (t) => {
    const ui = screen(t, remoteImage);
    const path = deferred<string>();
    const cancel = deferred<void>();
    const cleanup = deferred<void>();
    const command = sha ? 'continue_download_without_sha' : 'download_image';
    if (sha) ui.on('download_image', () => Promise.reject('[SHA_UNAVAILABLE] No SHA file'));
    ui.on(command, () => path.promise);
    ui.on('cancel_operation', () => cancel.promise);
    ui.on('cleanup_failed_download', () => cleanup.promise);
    await ui.idle();
    const confirmation = sha ? ui.ui.handleShaWarningConfirm() : null;
    await ui.idle();
    assert.equal(ui.args(command).length, 1);
    ui.on('get_block_devices', () => []);
    await ui.tick(POLLING.DEVICE_CHECK);
    assert.equal(ui.ui.stage, 'error');
    assert.equal(ui.ui.showShaWarning, false);
    const retry = ui.ui.handleRetry();
    if (sha) cancel.resolve();
    await ui.idle();
    assert.equal(ui.args('cleanup_failed_download').length, 0);
    path.resolve('/downloaded.img');
    await confirmation;
    await ui.idle();
    assert.equal(ui.args('flash_image').length, 0);
    cancel.resolve();
    await ui.idle();
    assert.equal(ui.args('cleanup_failed_download').length, 1);
    ui.on('get_block_devices', () => [block]);
    ui.on('flash_image', () => ok);
    cleanup.resolve();
    await retry;
    await ui.idle();
    assert.equal(ui.args('flash_image').length, 1);
    assert.equal(ui.ui.stage, 'complete');
  });
}

test('a stale target check and progress reply cannot change a newer retry', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const retryWrite = deferred<BlockFlashResult>();
  const probe = deferred<BlockDevice[]>();
  const poll = deferred<FlashProgress>();
  const cleanup = deferred<void>();
  ui.on('flash_image', () => write.promise);
  ui.on('get_block_devices', () => probe.promise);
  ui.on('get_flash_progress', () => poll.promise);
  ui.on('delete_decompressed_custom_image', () => cleanup.promise);
  await ui.idle();
  await ui.tick(POLLING.FLASH_PROGRESS);
  write.reject('[WRITE_FAILED:512] first run');
  await ui.idle();
  const retry = ui.ui.handleRetry();
  await ui.idle();
  assert.equal(ui.args('flash_image').length, 1);
  ui.on('flash_image', () => retryWrite.promise);
  ui.on('get_block_devices', () => [block]);
  cleanup.resolve();
  await ui.idle();
  assert.equal(ui.args('flash_image').length, 2);
  probe.resolve([]);
  poll.resolve({ ...flashProgress, is_finalizing: true });
  await ui.idle();
  assert.equal(ui.ui.stage, 'flashing');
  assert.equal(ui.ui.error, null);
  assert.equal(ui.args('cancel_operation').length, 0);
  retryWrite.resolve(ok);
  await retry;
});

test('the invoke uses the latest committed profile after async authorization', async (t) => {
  const ui = screen(t);
  const auth = deferred<boolean>();
  const write = deferred<BlockFlashResult>();
  ui.on('request_write_authorization', () => auth.promise);
  ui.on('flash_image', () => write.promise);
  await ui.idle();
  const profile = { timezone: 'UTC' };
  ui.setProfile(profile);
  auth.resolve(true);
  await ui.idle();
  assert.deepEqual(ui.args('flash_image')[0].autoconfig, profile);
  assert.equal(ui.ui.stage, 'applying_profile');
  assert.ok(ui.ui.phases.includes('prepare'));
  write.resolve(ok);
  await ui.idle();
});

test('a terminal result and in-flight poll cannot update an unmounted screen', async (t) => {
  const ui = screen(t);
  const write = deferred<BlockFlashResult>();
  const cancel = deferred<void>();
  const poll = deferred<FlashProgress>();
  ui.on('flash_image', () => write.promise);
  ui.on('cancel_operation', () => cancel.promise);
  ui.on('get_flash_progress', () => poll.promise);
  await ui.idle();
  const pendingCancel = ui.ui.handleCancel();
  await ui.tick(POLLING.FLASH_PROGRESS);
  ui.unmount();
  write.reject('[WRITE_FAILED:512] late');
  poll.resolve({ ...flashProgress, is_finalizing: true });
  cancel.resolve();
  await pendingCancel;
  await ui.idle();
  assert.equal(ui.lateUpdates, 0);
  assert.equal(ui.backs, 0);
  assert.equal(ui.args('delete_decompressed_custom_image').length, 0);
});

for (const outcome of ['success', 'failure', 'cancelled'] as const) {
  test(`QDL ${outcome} comes from the invoke, not Cancel ACK`, async (t) => {
    const ufs = outcome === 'failure';
    const ui = screen(t, { ...customImage, format: ufs ? 'sd' : 'qdl', storage: ufs ? 'ufs' : null }, edl);
    const write = deferred<void>();
    const cancel = deferred<void>();
    const command = ufs ? 'flash_qdl_ufs_image' : 'flash_qdl_image';
    ui.on(command, () => write.promise);
    ui.on('cancel_operation', () => cancel.promise);
    ui.on('get_flash_progress', () => ({ ...flashProgress, is_qdl_mode: true, qdl_stage: QDL_STAGE.FIREHOSE }));
    await ui.idle();
    const pendingCancel = ui.ui.handleCancel();
    cancel.resolve();
    await ui.idle();
    assert.equal(ui.ui.stage, ufs ? 'flashing' : 'extracting');
    if (outcome === 'success') write.resolve();
    else write.reject(outcome === 'cancelled' ? '[QDL_CANCELLED]' : '[QDL_DISCONNECTED] cable gone');
    await pendingCancel;
    await ui.idle();
    assert.equal(ui.ui.stage, { success: 'complete', failure: 'error', cancelled: 'cancelled' }[outcome]);
    if (outcome === 'failure') assert.equal(ui.ui.error, 'error.qdlDisconnected');
    if (outcome === 'cancelled') assert.equal(ui.ui.cancelledAfterWrite, true);
    assert.equal(ui.backs, 0);
    assert.deepEqual(ui.args('cancel_operation'), [{ operationId: ui.args(command)[0].operationId }]);
  });
}
