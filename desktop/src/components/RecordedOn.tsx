'use client';

// "Recorded on iPhone": shown on a meeting that came from another device, which is read only
// here. The device's general name comes from the shared library, never the owner's own name for it.

import { useEffect, useState } from 'react';
import { recordedOn } from '@/lib/connections';

export function RecordedOn({ meetingId, elsewhere }: { meetingId: string; elsewhere: boolean }) {
  const [device, setDevice] = useState<string | null>(null);
  useEffect(() => {
    setDevice(null);
    if (!elsewhere) return;
    let live = true;
    recordedOn(meetingId).then(
      (d) => live && setDevice(d),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [meetingId, elsewhere]);
  if (!elsewhere) return null;
  return (
    <span className="recorded-on" data-testid="recorded-on" title="Change it on the device that recorded it.">
      Recorded on {device ?? 'another device'}, read only
    </span>
  );
}
