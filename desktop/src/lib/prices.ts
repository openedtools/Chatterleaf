// About what a summary costs with a cloud model (parity, F-MOD-9), from prices written down on a
// date the page shows; nothing is looked up. Prices are dollars for a million tokens. `tokens`
// says a model counts more tokens for the same words. Plain functions, tested with bun.

import file from './prices.json';

type Price = { id: string; input: number; output: number; tokens?: number; recommended?: boolean };
type Service = { page: string; note?: string; models: Price[] };

const services = file.providers as Record<string, Service>;

/** Dollars for a one-hour meeting */
export function costOf(p: Price): number {
  return ((p.tokens ?? 1) * (file.meeting.input * p.input + file.meeting.output * p.output)) / 1_000_000;
}

/** "about $0.002", to one figure: more would claim to know more than this does */
export function costText(dollars: number): string {
  if (dollars < 0.001) return 'under $0.001';
  return `about $${Number(dollars.toPrecision(1))}`;
}

/** The price for a model's name; a dated name ("gpt-5.4-mini-2026-07-18") has its family's */
export function priceOf(provider: string, model: string): Price | null {
  const name = model.trim().toLowerCase().replace(/^models\//, '');
  const family = name.replace(/-(?:latest|\d{8}|\d{4}-\d{2}-\d{2})$/, '');
  return services[provider]?.models.find((p) => p.id === name || p.id === family) ?? null;
}

export type CostGuide = {
  /** What the chosen model costs, or null when its price is not on file */
  chosen: string | null;
  suggested: { id: string; cost: string };
  /** The chosen model is the suggested one */
  same: boolean;
  checked: string;
  page: string;
  note: string | null;
};

/** The cost guide for a provider's chosen model; null for a provider with no prices */
export function costGuide(provider: string, model: string): CostGuide | null {
  const s = services[provider];
  if (!s) return null;
  const chosen = priceOf(provider, model);
  const suggested = s.models.find((p) => p.recommended) ?? s.models[0];
  return {
    chosen: chosen && costText(costOf(chosen)),
    suggested: { id: suggested.id, cost: costText(costOf(suggested)) },
    same: chosen?.id === suggested.id,
    checked: file.checked,
    page: s.page,
    note: s.note ?? null,
  };
}
