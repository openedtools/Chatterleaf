'use client';

// How automatic names are put together (Settings, Summaries): fields and any words between them,
// with the name a made-up meeting would get shown underneath as it is typed. The core makes the
// preview with the rules real names use.

import { useEffect, useRef, useState } from 'react';
import { nameFormatPreview, problemText, setNameFormat } from '@/lib/api';
import { NAME_FIELDS } from '@/lib/settings';
import { Setting } from './parts';

export function NameFormat({ format, onSaved }: { format: string; onSaved: (format: string) => void }) {
  const [typed, setTyped] = useState(format);
  const [preview, setPreview] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => setTyped(format), [format]);
  useEffect(() => {
    let gone = false;
    const timer = window.setTimeout(
      () =>
        nameFormatPreview(typed).then(
          (p) => {
            if (gone) return;
            setPreview(p);
            setProblem(null);
          },
          (e) => !gone && setProblem(problemText(e)),
        ),
      120,
    );
    return () => {
      gone = true;
      window.clearTimeout(timer);
    };
  }, [typed]);
  const save = async (value: string) => {
    if (value.trim() === format) return;
    try {
      const kept = await setNameFormat(value);
      setTyped(kept);
      onSaved(kept);
      setProblem(null);
    } catch (e) {
      setProblem(problemText(e));
    }
  };
  const add = (field: string) => {
    const el = input.current;
    const at = el?.selectionStart ?? typed.length;
    const end = el?.selectionEnd ?? at;
    const before = typed.slice(0, at);
    const after = typed.slice(end);
    const next = `${before}${before && !/\s$/.test(before) ? ' ' : ''}${field}${after && !/^\s/.test(after) ? ' ' : ''}${after}`;
    setTyped(next);
    void save(next);
  };
  return (
    <Setting id="name-format" label="Name format" wide hint="What an automatic name is made of. Type words between the fields if you like.">
      <div className="name-format">
        <input
          ref={input}
          aria-labelledby="name-format-label"
          aria-describedby="name-format-preview"
          value={typed}
          spellCheck={false}
          onChange={(e) => setTyped(e.target.value)}
          onBlur={() => void save(typed)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if (e.key === 'Enter') void save(typed);
            if (e.key === 'Escape') setTyped(format);
          }}
        />
        <p className="name-fields">
          Add{' '}
          {NAME_FIELDS.map((f, i) => (
            <span key={f.field}>
              {/* Kept from taking the focus first, so the field goes in where the cursor was */}
              <button type="button" className="text-link" aria-label={`Add ${f.label}`} onMouseDown={(e) => e.preventDefault()} onClick={() => add(f.field)}>
                {f.label}
              </button>
              {i < NAME_FIELDS.length - 2 ? ', ' : i === NAME_FIELDS.length - 2 ? ' or ' : ''}
            </span>
          ))}
        </p>
        <p id="name-format-preview" className="name-preview" role="status">
          {problem ? <span className="settings-problem">{problem}</span> : preview !== null && <>A meeting now would be called <strong>{preview}</strong></>}
        </p>
      </div>
    </Setting>
  );
}
