import { createContext, useContext } from 'react';

/**
 * Where the open meeting was recorded ("iPhone", "Windows PC"), or null when that was on this
 * computer. A meeting from another device is read and copied here, moved and renamed here, and
 * edited only there (spec F-SYNC-5, F-SYNC-6).
 */
export const RecordedOnContext = createContext<string | null>(null);

export const useRecordedOn = () => useContext(RecordedOnContext);

/** "another device" is the name of a device that has not said what it is. */
export function recordedOnLabel(device: string): string {
  return device === 'another device' ? 'Recorded on another device' : `Recorded on your ${device}`;
}

/** Why an action is not here, and where it is. */
export function editThere(device: string, action = 'Edit it'): string {
  return `${recordedOnLabel(device)}. ${action} there.`;
}
