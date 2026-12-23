'use client';

// The pieces every settings section is made of: one row per setting (its name, the control, and a
// grey line saying what it does), a plain switch, a list of choices, and the open section's sheet
// of paper with one torn edge.

import type { ReactNode } from 'react';
import { MORE } from '@/lib/moreAbout';
import { tornEdge } from '../Paper';

/** One setting: its name, its control, one grey line explaining it, and more folded under it */
export function Setting({ id, label, hint, children, wide = false }: { id: string; label: string; hint?: ReactNode; children: ReactNode; wide?: boolean }) {
  return (
    <div className={`setting${wide ? ' wide' : ''}`} id={`setting-${id}`} data-setting={id} role="group" aria-labelledby={`${id}-label`}>
      <div className="setting-label" id={`${id}-label`}>
        {label}
      </div>
      <div className="setting-control">{children}</div>
      {hint && <p className="setting-hint">{hint}</p>}
      {MORE[id] && (
        <details className="setting-more">
          <summary aria-label={`More about this: ${label}`}>More about this</summary>
          {MORE[id].map((text) => (
            <p key={text}>{text}</p>
          ))}
        </details>
      )}
    </div>
  );
}

/** A plain on and off switch, named by the setting it sits in */
export function Switch({ on, onChange, labelledBy, disabled = false }: { on: boolean; onChange: (on: boolean) => void; labelledBy: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" className="switch" aria-checked={on} aria-labelledby={labelledBy} disabled={disabled} onClick={() => onChange(!on)}>
      <span className="knob" aria-hidden="true" />
    </button>
  );
}

export type Option = { value: string; label: string; hint?: string; disabled?: boolean; aside?: ReactNode };

/** A short list of choices, one chosen; each choice may carry its own grey line */
export function Choices({ name, value, options, onChange, labelledBy }: { name: string; value: string | null; options: Option[]; onChange: (value: string) => void; labelledBy: string }) {
  return (
    <div className="choices" role="radiogroup" aria-labelledby={labelledBy}>
      {options.map((o) => (
        <label key={o.value} className="choice" data-disabled={o.disabled || undefined}>
          <input type="radio" name={name} value={o.value} checked={value === o.value} disabled={o.disabled} onChange={() => onChange(o.value)} />
          <span className="choice-text">
            <span className="choice-label">{o.label}</span>
            {o.hint && <span className="choice-hint">{o.hint}</span>}
            {o.aside}
          </span>
        </label>
      ))}
    </div>
  );
}

/** The open section: one sheet of paper, torn along its top edge only */
export function Sheet({ label, children }: { label: string; children: ReactNode }) {
  return (
    <section className="settings-sheet" aria-label={label}>
      <svg className="settings-tear" viewBox="0 0 600 7" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={tornEdge(600, 5)} />
      </svg>
      <div className="settings-sheet-body">{children}</div>
    </section>
  );
}

/** A problem said plainly, where it happened */
export function Problem({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <p className="settings-problem" role="alert">
      {text}
    </p>
  );
}
