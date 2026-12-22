// The welcome on first run (plan AE5b), kept where the earlier app keeps it, so a person who set
// up the earlier app goes straight to Home.

import { invoke } from '@tauri-apps/api/core';

/** The first-run notice (F-CON-6): said on the welcome, and to read again under Privacy */
export const FIRST_RUN_NOTICE = 'For personal use. Do not record anything you are not allowed to record or keep on a personal computer.';

export type Onboarding = { completed: boolean; step: number };
export const getOnboarding = () => invoke<Onboarding>('onboarding_get');
export const setOnboarding = (step: number, completed: boolean) => invoke<Onboarding>('onboarding_set', { step, completed });
