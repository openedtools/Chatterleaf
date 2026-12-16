import { beforeEach, describe, expect, mock, test } from 'bun:test';

// A recording can start (from the tray) while an update downloads. Installing restarts Chatterleaf,
// so it checks again after the download and keeps the download for a later try.
const restarts: number[] = [];
mock.module('@tauri-apps/plugin-process', () => ({ relaunch: async () => { restarts.push(1); } }));
mock.module('@tauri-apps/plugin-updater', () => ({ check: async () => null }));
mock.module('@tauri-apps/api/core', () => ({ invoke: async () => false }));

const { installUpdate, RECORDING_BLOCKS_INSTALL } = await import('../../src/lib/updater');
const { recordingBusyStatus, setRecordingBusy } = await import('../../src/lib/recordingBusy');

function fakeUpdate() {
  const log: string[] = [];
  return { log, update: { download: async () => { log.push('download'); }, install: async () => { log.push('install'); } } };
}
const answers = (...values: boolean[]) => async () => values.shift() ?? false;

beforeEach(() => { restarts.length = 0; setRecordingBusy(false); });

describe('installUpdate', () => {
  test('no recording: downloads, installs, restarts', async () => {
    const { log, update } = fakeUpdate();
    await installUpdate(update as never, answers(false, false));
    expect(log).toEqual(['download', 'install']);
    expect(restarts.length).toBe(1);
  });

  test('a recording at the start: nothing downloads', async () => {
    const { log, update } = fakeUpdate();
    await expect(installUpdate(update as never, answers(true))).rejects.toThrow(RECORDING_BLOCKS_INSTALL);
    expect(log).toEqual([]);
  });

  test('a recording that starts during the download: not installed, and the download is kept', async () => {
    const { log, update } = fakeUpdate();
    await expect(installUpdate(update as never, answers(false, true))).rejects.toThrow(RECORDING_BLOCKS_INSTALL);
    expect(log).toEqual(['download']);
    expect(restarts.length).toBe(0);
    await installUpdate(update as never, answers(false, false));
    expect(log).toEqual(['download', 'install']);
    expect(restarts.length).toBe(1);
  });

  test('a failed install downloads again next time', async () => {
    const log: string[] = [];
    let fail = true;
    const update = { download: async () => { log.push('download'); }, install: async () => { if (fail) throw new Error('disk full'); log.push('install'); } };
    await expect(installUpdate(update as never, answers(false, false))).rejects.toThrow('disk full');
    fail = false;
    await installUpdate(update as never, answers(false, false));
    expect(log).toEqual(['download', 'download', 'install']);
  });

  test('while the page still stops or saves a meeting, installing waits (Rust has already finished)', async () => {
    const { log, update } = fakeUpdate();
    setRecordingBusy(true);
    await expect(installUpdate(update as never)).rejects.toThrow(RECORDING_BLOCKS_INSTALL);
    expect(log).toEqual([]);
  });
});

describe('recordingBusyStatus', () => {
  test('busy from starting until the meeting is saved', () => {
    for (const s of ['starting', 'recording', 'stopping', 'processing', 'saving']) expect(recordingBusyStatus(s)).toBe(true);
    for (const s of ['idle', 'completed', 'error']) expect(recordingBusyStatus(s)).toBe(false);
  });
});
