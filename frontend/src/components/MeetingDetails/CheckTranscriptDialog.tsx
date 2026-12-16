'use client';

import { useEffect, useMemo, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { Loader2 } from 'lucide-react';
import { toast } from 'sonner';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '../ui/dialog';
import { announceEdits, applySuggestion, checkTranscript, clock, editLine, kindOf, repeatedKinds, replaceEverywhere, type Suggestion } from '@/lib/transcriptEdits';

const buttonClass =
  'min-h-8 px-3 rounded-control border text-sm transition-colors bg-surface border-line-strong text-ink hover:bg-surface-hover disabled:opacity-60';
const primaryClass =
  'min-h-8 px-3 rounded-control border text-sm transition-colors bg-accent-strong border-accent-strong text-on-accent hover:bg-accent-strong-hover disabled:opacity-60';

/** "Check transcript" (plan PL5): the model suggests likely mistakes; each one waits for a yes. */
export function CheckTranscriptDialog({ open, onOpenChange, meetingId, onChanged }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  meetingId: string;
  onChanged: () => Promise<void>;
}) {
  const [suggestions, setSuggestions] = useState<Suggestion[] | null>(null);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The card whose correction is being edited, by line and words (not by position) */
  const [editing, setEditing] = useState<string | null>(null);
  /** While every card is being accepted: how many are done */
  const [accepting, setAccepting] = useState<{ done: number; total: number } | null>(null);
  /** What Accept all changed, so one Undo can put it back: each line before and after */
  const [accepted, setAccepted] = useState<{ count: number; lines: Map<string, { before: string; after: string }> } | null>(null);
  const [handled, setHandled] = useState(false);
  const keyOf = (s: Suggestion) => `${s.lineId}\u0000${s.find}`;

  useEffect(() => {
    if (!open) return;
    let stop: (() => void) | undefined;
    let gone = false;
    setSuggestions(null);
    setProblem(null);
    setProgress(null);
    setAccepted(null);
    setHandled(false);
    listen<{ meetingId: string; done: number; total: number }>('transcript-check-progress', ({ payload }) => {
      if (payload.meetingId === meetingId) setProgress({ done: payload.done, total: payload.total });
    }).then((u) => (gone ? u() : (stop = u))).catch(() => {});
    checkTranscript(meetingId)
      .then((found) => !gone && setSuggestions(found))
      .catch((error) => !gone && setProblem(typeof error === 'string' ? error : 'The check did not finish'));
    return () => {
      gone = true;
      stop?.();
    };
  }, [open, meetingId]);

  const repeated = useMemo(() => repeatedKinds(suggestions ?? []), [suggestions]);

  const drop = (match: (s: Suggestion, i: number) => boolean) => {
    setHandled(true);
    setSuggestions((all) => (all ?? []).filter((s, i) => !match(s, i)));
  };

  /** Accepts every card still shown, as it reads now. One that cannot be applied stays. */
  const acceptEverything = async () => {
    const todo = (suggestions ?? []).filter((s) => s.replace.trim());
    setBusy(true);
    setEditing(null);
    const lines = new Map<string, { before: string; after: string }>();
    const failed = new Set<string>();
    for (const [i, s] of todo.entries()) {
      setAccepting({ done: i, total: todo.length });
      try {
        const after = await applySuggestion(meetingId, s);
        lines.set(s.lineId, { before: lines.get(s.lineId)?.before ?? s.lineText, after });
      } catch {
        failed.add(keyOf(s));
      }
    }
    const count = todo.length - failed.size;
    drop((s) => s.replace.trim() !== '' && !failed.has(keyOf(s)));
    setSuggestions((all) => (all ?? []).map((o) => ({ ...o, lineText: lines.get(o.lineId)?.after ?? o.lineText })));
    if (count > 0) setAccepted({ count, lines });
    if (failed.size > 0) toast.error(`${failed.size} could not be changed, because the line's words are different now`);
    setAccepting(null);
    announceEdits();
    await onChanged().catch(() => {});
    setBusy(false);
  };

  /** Puts back the lines Accept all changed, to how they read just before. Earlier edits stay. */
  const undoEverything = async () => {
    if (!accepted) return;
    setBusy(true);
    const left = new Map(accepted.lines);
    for (const [lineId, { before, after }] of accepted.lines) {
      try {
        await editLine(meetingId, lineId, before, after);
        left.delete(lineId);
      } catch {
        // Changed again since: that newer text stays
      }
    }
    setAccepted(null);
    if (left.size > 0) toast.error(`${left.size} line${left.size === 1 ? ' was' : 's were'} changed again since, so ${left.size === 1 ? 'it was' : 'they were'} left`);
    else toast.success('The changes were undone');
    announceEdits();
    await onChanged().catch(() => {});
    setBusy(false);
  };

  const accept = async (s: Suggestion, i: number) => {
    setBusy(true);
    try {
      // Applied to the line as it is now, so an earlier fix to it stays
      const now = await applySuggestion(meetingId, s);
      drop((_, j) => j === i);
      // Other cards for this line show its new text
      setSuggestions((all) => (all ?? []).map((o) => (o.lineId === s.lineId ? { ...o, lineText: now } : o)));
      setEditing(null);
      announceEdits();
      await onChanged();
    } catch (error) {
      toast.error(typeof error === 'string' ? error : 'The change could not be saved');
    } finally {
      setBusy(false);
    }
  };

  const acceptAll = async (s: Suggestion) => {
    setBusy(true);
    try {
      const count = await replaceEverywhere(meetingId, s.find, s.replace);
      drop((o) => kindOf(o) === kindOf(s));
      // Lines changed everywhere: other cards show the new text, or go if their words went
      setSuggestions((all) => (all ?? []).map((o) => ({ ...o, lineText: applyFixAll(o.lineText, s.find, s.replace) })).filter((o) => o.lineText.includes(o.find)));
      toast.success(`Changed ${count} line${count === 1 ? '' : 's'}`);
      announceEdits();
      await onChanged();
    } catch (error) {
      toast.error(typeof error === 'string' ? error : 'The changes could not be saved');
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-[640px]">
        <DialogHeader>
          <DialogTitle>Check transcript</DialogTitle>
          <DialogDescription>
            The summary model suggests words that were probably misheard. Nothing changes until you accept it, and every
            change can be undone from the line.
          </DialogDescription>
        </DialogHeader>
        <div aria-live="polite" className="max-h-[60vh] space-y-3 overflow-y-auto py-2">
          {problem && <p className="text-sm text-danger">{problem}</p>}
          {!problem && suggestions === null && (
            <p className="flex items-center gap-2 text-sm text-ink-muted">
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
              {progress ? `Checking part ${Math.min(progress.done + 1, progress.total)} of ${progress.total}...` : 'Checking...'}
            </p>
          )}
          {suggestions?.length === 0 && !accepted && <p className="text-sm text-ink">{handled ? 'Nothing left to check.' : 'No likely mistakes found.'}</p>}
          {accepted && (
            <div className="flex flex-wrap items-center gap-3 text-sm text-ink">
              <span>Accepted {accepted.count} change{accepted.count === 1 ? '' : 's'}.</span>
              <button className={buttonClass} disabled={busy} onClick={() => void undoEverything()}>Undo {accepted.count === 1 ? 'it' : 'them all'}</button>
            </div>
          )}
          {suggestions?.map((s, i) => (
            <div key={`${s.lineId}-${s.find}`} className="space-y-2 rounded-card border border-line bg-surface p-3">
              <p className="text-xs text-ink-muted">{clock(s.start)} {s.reason}</p>
              <p className="text-sm text-ink">
                <span className="rounded-sm bg-danger-tint px-0.5 line-through">{s.find}</span>
                {' '}
                <span className="rounded-sm bg-success-tint px-0.5">{s.replace}</span>
              </p>
              <p className="text-xs text-ink-muted">{s.lineText}</p>
              {editing === keyOf(s) && (
                <input
                  aria-label="Correction"
                  value={s.replace}
                  autoFocus
                  onChange={(e) => setSuggestions((all) => (all ?? []).map((o, j) => (j === i ? { ...o, replace: e.target.value } : o)))}
                  onKeyDown={(e) => e.key === 'Enter' && s.replace.trim() && accept(s, i)}
                  className="w-full rounded-control border border-line-strong bg-paper px-2 py-1 text-sm text-ink focus:outline-none focus:ring-2 focus:ring-accent"
                />
              )}
              <div className="flex flex-wrap gap-2">
                <button className={primaryClass} disabled={busy || !s.replace.trim()} onClick={() => accept(s, i)} aria-label={`Accept ${s.replace} for ${s.find}`}>Accept</button>
                {editing !== keyOf(s) && <button className={buttonClass} disabled={busy} onClick={() => setEditing(keyOf(s))} aria-label={`Edit the correction for ${s.find}`}>Edit</button>}
                <button className={buttonClass} disabled={busy} onClick={() => drop((_, j) => j === i)} aria-label={`Skip the suggestion for ${s.find}`}>Skip</button>
                {repeated.has(kindOf(s)) && (
                  <button className={buttonClass} disabled={busy} onClick={() => acceptAll(s)}>
                    Accept all {repeated.get(kindOf(s))}, and every other &quot;{s.find}&quot;
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>
        {suggestions && suggestions.length > 1 && (
          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-line pt-3">
            <p className="text-sm text-ink-muted" aria-live="polite">
              {accepting ? `Changing ${accepting.done + 1} of ${accepting.total}...` : 'Skip any that look wrong, then accept the rest.'}
            </p>
            <button className={primaryClass} disabled={busy} onClick={() => void acceptEverything()}>Accept all {suggestions.length}</button>
          </div>
        )}
        <p className="text-xs text-ink-muted">AI generated suggestions. They use the model chosen in Settings, Models.</p>
      </DialogContent>
    </Dialog>
  );
}

/** Every whole-word `find` in `text` replaced, as the backend's Accept all does. */
function applyFixAll(text: string, find: string, replace: string): string {
  const escaped = find.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return text.replace(new RegExp(`(^|\\b|\\s)${escaped}(\\b|\\s|$)`, 'g'), (_, a, b) => `${a}${replace}${b}`);
}
