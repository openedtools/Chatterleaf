'use client';

// Plain guidance on telling people they are recorded (plan AE5b, F-CON-4), opened from the
// recording reminder's "Read more". General guidance, with lines ready to copy.

import Link from 'next/link';
import { useState } from 'react';
import { openLink, problemText } from '@/lib/api';

const SPOKEN = 'Before we start: I am recording this meeting so I can write up notes afterwards. Is everyone happy with that?';
const INVITE = 'I record and transcribe our meetings on my own computer to keep accurate notes. Tell me if you would rather I did not.';

function CopyLine({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return (
    <p className="consent-line">
      <span>{text}</span>{' '}
      <button
        type="button"
        className="quiet-button"
        onClick={() =>
          void navigator.clipboard.writeText(text).then(
            () => setDone(true),
            () => setDone(false),
          )
        }
      >
        {done ? 'Copied' : 'Copy'}
      </button>
    </p>
  );
}

export default function ConsentPage() {
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <article className="consent-page" data-testid="consent">
      <h1>Telling people you are recording</h1>
      <h2>Why it matters</h2>
      <p>
        Recording a conversation, or only writing it down word for word, can need everyone&apos;s agreement where you or they are. The rules differ between countries and
        states, and workplaces often have their own. Asking first is also simply kind.
      </p>
      <h2>What to do</h2>
      <ul>
        <li>Say at the start that you are recording, and why.</li>
        <li>Wait for a clear yes from everyone. If someone says no, stop.</li>
        <li>Follow your organization&apos;s policy on recordings and notes.</li>
        <li>When someone joins late, tell them too.</li>
      </ul>
      <h2>Words you can use</h2>
      <p>At the start of a meeting:</p>
      <CopyLine text={SPOKEN} />
      <p>In an invitation:</p>
      <CopyLine text={INVITE} />
      <h2>Transcript only</h2>
      <p>
        With &ldquo;Transcript only&rdquo; no audio is kept, only the words. That keeps less, but it does not change whether you need people&apos;s agreement.
      </p>
      <h2>State by state</h2>
      <p>
        In the United States the rules are set by each state. The Reporters Committee for Freedom of the Press keeps a{' '}
        <button type="button" className="text-link" onClick={() => openLink('recording-guide').then(() => setProblem(null), (e) => setProblem(problemText(e)))}>
          guide to recording in every state
        </button>
        . It opens in your browser.
      </p>
      {problem && (
        <p className="settings-problem" role="alert">
          {problem}
        </p>
      )}
      <p className="consent-foot">This is general guidance, not legal advice.</p>
      <p>
        <Link className="text-link" href="/record/">
          Back to the recording
        </Link>
      </p>
    </article>
  );
}
