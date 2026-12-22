'use client';

// General: how the window looks (light, dark or as the system is; the text size; less motion),
// notifications for recordings, what the close button does, and the keys that reach everything.

import { useEffect, useState } from 'react';
import { setNotifications } from '@/lib/api';
import type { Preferences } from '@/lib/types';
import { readLook, saveLook, type Look, type Motion, type TextSize, type Theme } from '@/lib/look';
import { onMac } from '@/lib/keys';
import { Choices, Setting, Switch } from './parts';

const THEME_CHOICES: { value: Theme; label: string; hint: string }[] = [
  { value: 'system', label: 'As the system is', hint: 'Light by day and dark by night, if the computer switches.' },
  { value: 'light', label: 'Light', hint: 'Cream paper.' },
  { value: 'dark', label: 'Dark', hint: 'Warm dark paper.' },
];

const TEXT_CHOICES: { value: TextSize; label: string }[] = [
  { value: 'small', label: 'Smaller' },
  { value: 'normal', label: 'Usual' },
  { value: 'large', label: 'Larger' },
  { value: 'larger', label: 'Largest' },
];

export function GeneralSection({ prefs, savePref }: { prefs: Preferences | null; savePref: (change: Partial<Preferences>, work: () => Promise<void>) => void }) {
  const [look, setLook] = useState<Look | null>(null);
  useEffect(() => setLook(readLook(typeof localStorage === 'undefined' ? null : localStorage)), []);
  if (!look) return null;
  const change = (next: Partial<Look>) => {
    const all = { ...look, ...next };
    setLook(all);
    saveLook(all);
  };
  const mod = onMac() ? 'Command' : 'Control';
  return (
    <>
      <Setting id="appearance" label="Appearance" wide hint="Changes the whole window at once.">
        <Choices name="appearance" value={look.theme} labelledBy="appearance-label" options={THEME_CHOICES} onChange={(v) => change({ theme: v as Theme })} />
      </Setting>
      <Setting id="text-size" label="Text size" hint="Makes everything in the window larger or smaller, the controls too.">
        <select aria-labelledby="text-size-label" value={look.text} onChange={(e) => change({ text: e.target.value as TextSize })}>
          {TEXT_CHOICES.map((c) => (
            <option key={c.value} value={c.value}>
              {c.label}
            </option>
          ))}
        </select>
      </Setting>
      <Setting id="less-motion" label="Less motion" hint="Pages appear without the paper unfolding. On by itself when the computer asks for reduced motion.">
        <Switch on={look.motion === 'reduce'} labelledBy="less-motion-label" onChange={(on) => change({ motion: (on ? 'reduce' : 'system') as Motion })} />
      </Setting>
      <Setting id="notifications" label="Notify me when a recording starts and ends" hint="A system notification, without the name of the meeting.">
        <Switch
          on={prefs?.notifications ?? false}
          disabled={!prefs}
          labelledBy="notifications-label"
          onChange={(on) => savePref({ notifications: on }, () => setNotifications(on))}
        />
      </Setting>
      <Setting id="close-window" label="Closing the window" hint="Chatterleaf keeps running in the menu bar, so a recording and sync go on. Quit it from there.">
        <span className="value">Keeps running</span>
      </Setting>
      <Setting id="keys" label="Keys" wide hint="Tab moves between controls and Shift and Tab goes back; Return or Space presses a button.">
        <ul className="connection-list" aria-label="Keys">
          <li>
            <span>Find a meeting, or a setting here</span>
            <kbd>{mod} F</kbd>
          </li>
          <li>
            <span>Close a menu or a question</span>
            <kbd>Escape</kbd>
          </li>
          <li>
            <span>Move along a list of choices</span>
            <kbd>Arrow keys</kbd>
          </li>
        </ul>
      </Setting>
    </>
  );
}
