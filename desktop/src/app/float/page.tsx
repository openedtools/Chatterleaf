'use client';

// The floating recorder: a small window that stays on top while recording. At rest it is just the
// leaf with its line and the time on a small paper label; on hover it opens into a slim strip with
// Pause, Stop, Bookmark and the last line heard. Dragged by its paper; the leaf opens the app.

import { useEffect, useRef, useState } from 'react';
import { inApp } from '@/lib/api';
import { clock, showMainWindow } from '@/lib/recording';
import { useRecorder } from '@/components/Recorder';
import { LeafLine, PaperButton, PaperSlip } from '@/components/RecordingPaper';

const REST = { w: 176, h: 72 };
const OPEN = { w: 560, h: 72 };

async function resize(open: boolean) {
  if (!inApp()) return;
  const { getCurrentWindow, LogicalSize } = await import('@tauri-apps/api/window');
  const size = open ? OPEN : REST;
  await getCurrentWindow().setSize(new LogicalSize(size.w, size.h));
}

export default function FloatingRecorder() {
  const r = useRecorder();
  const [open, setOpen] = useState(false);
  const closing = useRef<number | null>(null);
  const [marked, setMarked] = useState<string | null>(null);
  useEffect(() => {
    if (!marked) return;
    const t = window.setTimeout(() => setMarked(null), 2500);
    return () => window.clearTimeout(t);
  }, [marked]);
  const live = r.live;
  useEffect(() => {
    void resize(open).catch(() => {});
  }, [open]);
  const enter = () => {
    if (closing.current) window.clearTimeout(closing.current);
    setOpen(true);
  };
  // A short wait before closing, so moving to a button does not shut the strip
  const leave = () => {
    closing.current = window.setTimeout(() => setOpen(false), 450);
  };
  const paused = live?.phase === 'paused';
  const saving = live?.phase === 'saving' || live?.phase === 'saved';
  const last = live?.lines.at(-1)?.text;
  return (
    <div className="float" data-open={open} data-testid="float" onMouseEnter={enter} onMouseLeave={leave} onFocus={enter}>
      <PaperSlip fill="rgb(var(--paper))" seed={4} />
      <div className="float-rest" data-tauri-drag-region>
        <button type="button" className="float-leaf" aria-label="Open Chatterleaf" onClick={() => void showMainWindow().catch(() => {})}>
          <LeafLine paused={!live || paused || saving} height={56} leafSize={44} width={72} />
        </button>
        <span className="float-label" data-tauri-drag-region>
          <PaperSlip fill="rgb(var(--surface))" seed={2} />
          <span className={`float-dot${paused ? ' paused' : ''}`} aria-hidden="true" />
          <span role="timer" aria-label={`${paused ? 'Paused' : 'Recording'}, ${clock(live?.seconds ?? 0)}`}>{saving ? 'Saving' : clock(live?.seconds ?? 0)}</span>
        </span>
      </div>
      {open && (
        <div className="float-strip">
          {paused ? (
            <PaperButton small seed={1} onClick={() => void r.resume()} disabled={!live || saving}>
              Resume
            </PaperButton>
          ) : (
            <PaperButton small seed={1} onClick={() => void r.pause()} disabled={!live || saving}>
              Pause
            </PaperButton>
          )}
          <PaperButton small seed={3} onClick={() => void r.bookmark().then((at) => at !== null && setMarked(`Bookmark at ${clock(at)}`))} disabled={!live || saving}>
            Bookmark
          </PaperButton>
          <PaperButton small tone="stop" seed={5} onClick={() => void r.stop()} disabled={!live || saving}>
            Stop
          </PaperButton>
          <p className="float-last" title={marked ?? last} role="status" aria-live={marked ? 'polite' : 'off'}>
            {marked ?? last ?? (live?.model === 'loading' ? 'Getting ready\u2026' : 'Listening\u2026')}
          </p>
          <button type="button" className="float-hide" aria-label="Hide the floating recorder" onClick={() => void r.setFloat(false)}>
            <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true" focusable="false">
              <path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
            </svg>
          </button>
        </div>
      )}
    </div>
  );
}
