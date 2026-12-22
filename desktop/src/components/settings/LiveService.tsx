'use client';

// Settings, Transcription: who writes live recordings down. This computer, or Soniox, which is
// sent the sound; that choice waits until cloud services are allowed and a key is saved. The
// prices of such services are compared under it.

import { useCallback, useEffect, useState } from 'react';
import { chooseSpeechService, inApp, openLink, problemText, setSpeechServiceKey, speechService } from '@/lib/api';
import type { SpeechServiceView } from '@/lib/types';
import { priceRows, PRICES_CHECKED, serviceNeeds } from '@/lib/speechPrices';
import { Choices, Problem, Setting } from './parts';

export function LiveService({ allowCloud, goTo, onChosen }: { allowCloud: boolean; goTo: (setting: string) => void; onChosen: (view: SpeechServiceView) => void }) {
  const [view, setView] = useState<SpeechServiceView | null>(null);
  const [key, setKey] = useState('');
  const [problem, setProblem] = useState<string | null>(null);

  const act = useCallback(
    async (work: () => Promise<SpeechServiceView>) => {
      try {
        const v = await work();
        setView(v);
        onChosen(v);
        setProblem(null);
      } catch (e) {
        setProblem(problemText(e));
      }
    },
    [onChosen],
  );
  useEffect(() => {
    if (inApp()) void act(speechService);
  }, [act, allowCloud]);

  if (!view) return <Problem text={problem} />;
  const chosen = view.chosen === 'soniox';
  const needs = serviceNeeds(view);
  return (
    <>
      <Setting id="live-service" label="Who writes down live recordings" wide hint="Imported files and transcribing again always use the speech model above.">
        <Choices
          labelledBy="live-service-label"
          name="live-service"
          value={chosen ? 'soniox' : 'here'}
          onChange={(v) => void act(() => chooseSpeechService(v === 'soniox' ? 'soniox' : null))}
          options={[
            { value: 'here', label: 'This computer', hint: 'The speech model above. No sound leaves the computer.' },
            {
              value: 'soniox',
              label: 'Soniox',
              hint: `Sends audio to Soniox. ${view.allow_cloud ? 'Many languages, and it tells speakers apart. Priced by the hour, pauses included.' : 'Needs cloud services allowed.'}`,
              disabled: !view.allow_cloud && !chosen,
            },
          ]}
        />
        {!view.allow_cloud && (
          <button type="button" className="text-link service-more" onClick={() => goTo('cloud')}>
            Cloud services are off. Change that under Privacy
          </button>
        )}
        {(chosen || view.allow_cloud) && (
          <>
            {needs && (
              <p className="service-needs" role="status">
                {needs}
              </p>
            )}
            <div className="ai-detail">
            <label htmlFor="soniox-key">Soniox API key</label>
            <div className="field">
              <input
                id="soniox-key"
                type="password"
                autoComplete="off"
                value={key}
                placeholder={view.has_key ? 'Saved. Type to replace it.' : 'Needed'}
                onChange={(e) => setKey(e.target.value)}
              />
              <button
                type="button"
                className="quiet-button"
                disabled={!key.trim()}
                onClick={() => {
                  const k = key;
                  setKey('');
                  void act(() => setSpeechServiceKey(k));
                }}
              >
                Save key
              </button>
              {view.has_key && (
                <button type="button" className="quiet-button" onClick={() => void act(() => setSpeechServiceKey(''))}>
                  Remove key
                </button>
              )}
            </div>
            <p className="hint">
              Kept in the system&apos;s credential store, never shown again.{' '}
              <button type="button" className="source-link" onClick={() => void openLink('soniox-keys').catch((e) => setProblem(problemText(e)))}>
                Get a key from Soniox
              </button>
            </p>
            </div>
          </>
        )}
        <Problem text={problem} />
      </Setting>
      <Setting id="speech-prices" label="What such services cost" wide hint="This computer costs nothing. Prices in US dollars for an hour of sound.">
        <PriceSheet onProblem={setProblem} />
      </Setting>
    </>
  );
}

function PriceSheet({ onProblem }: { onProblem: (text: string) => void }) {
  return (
    <div className="price-sheet">
      <table>
        <caption className="visually-hidden">Speech to text services compared</caption>
        <thead>
          <tr>
            <th scope="col">Service</th>
            <th scope="col">Live</th>
            <th scope="col">From a file</th>
            <th scope="col">Telling speakers apart</th>
          </tr>
        </thead>
        <tbody>
          {priceRows().map((r) => (
            <tr key={r.id}>
              <th scope="row">
                <button type="button" className="source-link" aria-label={`${r.name}, its price page opens in the browser`} onClick={() => void openLink(`price:${r.id}`).catch((e) => onProblem(problemText(e)))}>
                  {r.name}
                </button>
                {r.note && <span className="price-note">{r.note}</span>}
              </th>
              <td>{r.live}</td>
              <td>{r.file}</td>
              <td>{r.speakers}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="hint">Checked on {PRICES_CHECKED}. Prices change: each name opens the company&apos;s own page. Only Soniox is built in.</p>
    </div>
  );
}
