'use client';

// How summaries and names are made by themselves (parity): a summary when a recording ends, the
// language summaries are written in, and the format of an automatic name with a live example.

import { useEffect, useRef, useState } from 'react';
import { nameFormat, problemText, setNameFormat, tryNameFormat } from '@/lib/api';
import { LANGUAGES } from '@/lib/languages';
import { readFlag, writeFlag } from '@/lib/settings';
import { defaultLanguage, setDefaultLanguage } from '@/lib/summaryLanguage';
import { AUTO_SUMMARY_KEY } from '../AfterRecording';
import { Setting, Switch } from './parts';

export function SummaryHabits() {
  const [auto, setAuto] = useState(false);
  const [language, setLanguage] = useState<string | null>(null);
  useEffect(() => {
    setAuto(readFlag(AUTO_SUMMARY_KEY, false));
    setLanguage(defaultLanguage());
  }, []);
  return (
    <>
      <Setting id="auto-summary" label="Summarise when a recording ends" hint="Writes a summary by itself, with the model above. Imported recordings wait until you ask.">
        <Switch
          on={auto}
          onChange={(on) => {
            setAuto(on);
            writeFlag(AUTO_SUMMARY_KEY, on);
          }}
          labelledBy="auto-summary-label"
        />
      </Setting>
      <Setting id="summary-language" label="Language of summaries" hint="A meeting can have its own, under Options beside its summary.">
        <select
          aria-labelledby="summary-language-label"
          value={language ?? ''}
          onChange={(e) => {
            const code = e.target.value || null;
            setLanguage(code);
            setDefaultLanguage(code);
          }}
        >
          <option value="">Auto: as the meeting</option>
          {[...LANGUAGES]
            .sort((a, b) => a.name.localeCompare(b.name, 'en'))
            .map((l) => (
              <option key={l.code} value={l.code}>
                {l.name}
              </option>
            ))}
        </select>
      </Setting>
    </>
  );
}

const PARTS = ['{topic}', '{date}', '{short date}', '{time}', '{folder}'];

export function NameFormatSetting() {
  const [text, setText] = useState<string | null>(null);
  const [example, setExample] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const saved = useRef('');
  const field = useRef<HTMLInputElement>(null);
  const asked = useRef(0);
  useEffect(() => {
    nameFormat()
      .then((f) => {
        saved.current = f.format;
        setText(f.format);
        setExample(f.example);
      })
      .catch(() => {});
  }, []);
  const change = (value: string) => {
    setText(value);
    const mine = (asked.current += 1);
    tryNameFormat(value)
      .then((f) => {
        // An answer to an earlier letter never lands on a later one
        if (mine !== asked.current) return;
        setExample(f.example);
        setProblem(null);
      })
      .catch((e) => mine === asked.current && setProblem(problemText(e)));
  };
  const save = async () => {
    if (text === null || text === saved.current) return;
    try {
      const f = await setNameFormat(text);
      asked.current += 1;
      saved.current = f.format;
      setText(f.format);
      setExample(f.example);
      setProblem(null);
    } catch (e) {
      setProblem(problemText(e));
    }
  };
  const add = (part: string) => {
    const el = field.current;
    const now = text ?? '';
    const from = el?.selectionStart ?? now.length;
    const to = el?.selectionEnd ?? now.length;
    const before = now.slice(0, from);
    const gap = before && !before.endsWith(' ') ? ' ' : '';
    change(before + gap + part + now.slice(to));
    requestAnimationFrame(() => {
      el?.focus();
      const at = before.length + gap.length + part.length;
      el?.setSelectionRange(at, at);
    });
  };
  return (
    <Setting id="name-format" label="Name format" wide hint="Used for automatic names and for Suggest a name.">
      {text !== null && (
        <div className="name-format">
          <input
            ref={field}
            aria-labelledby="name-format-label"
            aria-describedby="name-format-example"
            value={text}
            maxLength={120}
            spellCheck={false}
            onChange={(e) => change(e.target.value)}
            onBlur={(e) => {
              // Going to one of the parts below is still editing
              if (!e.relatedTarget || !(e.relatedTarget as HTMLElement).closest('.name-parts')) void save();
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void save();
            }}
          />
          <span className="name-parts">
            Add{' '}
            {PARTS.map((p) => (
              <button key={p} type="button" className="text-link" aria-label={`Add ${p.slice(1, -1)}`} onClick={() => add(p)}>
                {p.slice(1, -1)}
              </button>
            ))}
          </span>
          <p id="name-format-example" className="name-example" role="status">
            {example}
          </p>
          {problem && (
            <p className="model-problem" role="alert">
              {problem}
            </p>
          )}
        </div>
      )}
    </Setting>
  );
}
