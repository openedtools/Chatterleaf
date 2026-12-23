'use client';

// Opens the welcome once, on first run, from Home (plan AE5b)

import { usePathname, useRouter } from 'next/navigation';
import { useEffect } from 'react';
import { inApp } from '@/lib/api';
import { getOnboarding } from '@/lib/onboarding';

let checked = false;

export function FirstRun() {
  const path = usePathname();
  const router = useRouter();
  useEffect(() => {
    if (checked || !inApp() || path !== '/') return;
    checked = true;
    getOnboarding()
      .then((o) => {
        if (!o.completed) router.replace('/welcome/');
      })
      .catch(() => {});
  }, [path, router]);
  return null;
}
