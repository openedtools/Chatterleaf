'use client';

// The Models page moved into Settings (Transcription and Summaries); an old link lands there.

import { useRouter } from 'next/navigation';
import { useEffect } from 'react';

export default function ModelsMoved() {
  const router = useRouter();
  useEffect(() => router.replace('/settings/?section=transcription'), [router]);
  return null;
}
