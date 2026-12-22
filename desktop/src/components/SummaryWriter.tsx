'use client';

// Writing a summary from the meeting page: the template, "Write summary" (or "Write again"), the
// summary appearing as the model writes it, Stop, and a plain sentence when it fails. The core
// does the work and reports through `summary` events; this keeps the page in step with them.

import { useCallback, useEffect, useRef, useState } from 'react';
import { cancelSummary, inApp, onSummary, summaryTemplates, writeSummary } from '@/lib/api';
import { languageToSend } from '@/lib/summaryLanguage';
import { apply, type Phase } from '@/lib/summary';
import type { DecisionTime, Meeting, TemplateInfo } from '@/lib/types';

export type { Phase };

export type Writer = {
  phase: Phase;
  /** The summary to show: the saved one, or the one being written */
  text: string | null;
  decisionTimes: DecisionTime[];
  /** "Reading part 2 of 4" while a long meeting is read */
  step: string | null;
  problem: string | null;
  templates: TemplateInfo[];
  template: string;
  setTemplate: (id: string) => void;
  write: () => void;
  stop: () => void;
  /** AE6: a summary changed by hand */
  replace: (text: string) => void;
  /** Parity: the summary shown is one the person pasted in */
  pasted: boolean;
  /** Parity: a summary just pasted in, instead of whatever was there or being written */
  paste: (text: string) => void;
};

export function useSummaryWriter(meeting: Meeting, onRenamed: (title: string) => void): Writer {
  const [state, setState] = useState(() => ({
    phase: (meeting.summary_status === 'pending' ? 'writing' : meeting.summary_status === 'failed' ? 'failed' : 'idle') as Phase,
    text: meeting.summary_markdown,
    live: '',
    step: null as string | null,
    problem: meeting.summary_status === 'failed' ? meeting.summary_error : null,
    times: meeting.decision_times,
  }));
  const [pasted, setPasted] = useState(meeting.summary_pasted ?? false);
  const [templates, setTemplates] = useState<TemplateInfo[]>([]);
  const [template, setTemplate] = useState(meeting.kind === 'thoughts' ? 'thought_prompt' : 'standard_meeting');
  const renamed = useRef(onRenamed);
  renamed.current = onRenamed;

  useEffect(() => {
    if (!inApp()) return;
    let live = true;
    let stop: (() => void) | null = null;
    summaryTemplates()
      .then((t) => live && setTemplates(t))
      .catch(() => {});
    onSummary((e) => {
      if (e.meeting_id !== meeting.id) return;
      if (e.state === 'renamed' && e.title) renamed.current(e.title);
      if (e.state === 'done') setPasted(false);
      setState((s) => apply(s, e));
    }).then((unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [meeting.id]);

  const write = useCallback(() => {
    setState((s) => ({ ...s, phase: 'starting', problem: null, live: '' }));
    writeSummary(meeting.id, template, languageToSend(meeting.id)).catch((e) => setState((s) => ({ ...s, phase: 'failed', problem: String(e) })));
  }, [meeting.id, template]);

  const stop = useCallback(() => {
    cancelSummary(meeting.id)
      .then((running) => {
        // Nothing was running here (an app closed while writing): show the summary as it is
        if (!running) setState((s) => ({ ...s, phase: 'idle', live: '', step: null }));
      })
      .catch(() => {});
  }, [meeting.id]);

  const busy = state.phase === 'starting' || state.phase === 'reading' || state.phase === 'writing';
  return {
    phase: state.phase,
    text: busy && state.live ? state.live : state.text,
    decisionTimes: state.times,
    step: state.step,
    problem: state.problem,
    templates,
    template,
    setTemplate,
    write,
    stop,
    // AE6: a summary changed by hand, shown at once
    replace: (text: string) => setState((s) => ({ ...s, text })),
    pasted,
    paste: (text: string) => {
      setPasted(true);
      setState((s) => ({ ...s, phase: 'idle', text, live: '', step: null, problem: null, times: [] }));
    },
  };
}
