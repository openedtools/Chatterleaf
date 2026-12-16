// Whether the page is still busy with a recording: from starting until the meeting is saved.
// Rust stops recording before the page has saved the meeting, so an update install (which
// restarts Chatterleaf) asks both. Set by RecordingStateProvider; read by the updater.
let busy = false;

export const setRecordingBusy = (value: boolean): void => { busy = value; };
export const recordingBusy = (): boolean => busy;

/** Every status between idle and a finished (or failed) save counts as busy. */
export const recordingBusyStatus = (status: string): boolean => !['idle', 'completed', 'error'].includes(status);
