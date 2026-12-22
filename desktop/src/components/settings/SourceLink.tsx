'use client';

// Where a model comes from: its page at the fixed version the app downloads, in the browser

import { useState } from 'react';
import { openLink, problemText } from '@/lib/api';

export function SourceLink({ id, label }: { id: string; label: string }) {
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <>
      <button
        type="button"
        className="source-link"
        aria-label={`Source of ${label}, opens in the browser`}
        onClick={() => openLink(`model:${id}`).then(() => setProblem(null), (e) => setProblem(problemText(e)))}
      >
        Source
      </button>
      {problem && (
        <span className="model-problem" role="alert">
          {' '}
          {problem}
        </span>
      )}
    </>
  );
}
