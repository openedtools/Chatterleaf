// The welcome on first run (plan AE5b), kept where the earlier app keeps it, so a person who set
// up the earlier app goes straight to Home.

import { invoke } from '@tauri-apps/api/core';

export type Onboarding = { completed: boolean; step: number };
export const getOnboarding = () => invoke<Onboarding>('onboarding_get');
export const setOnboarding = (step: number, completed: boolean) => invoke<Onboarding>('onboarding_set', { step, completed });
