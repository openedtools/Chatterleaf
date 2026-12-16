import { describe, expect, test } from 'bun:test';
import { cheapestModel, costLine, findPrice, formatMeetingCost, meetingCost, PRICES } from '@/lib/cloudPrices';

// The cost guide (plan Q2): prices live in src/config/cloud-prices.json, not in code.
describe('cloud prices', () => {
  test('the price file has a date, a link and one recommended model per provider', () => {
    expect(PRICES.checked).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    for (const [name, p] of Object.entries(PRICES.providers)) {
      expect(p.pricesUrl, name).toMatch(/^https:\/\//);
      expect(p.models.filter((m) => m.recommended), name).toHaveLength(1);
    }
  });

  test('a meeting costs 12,000 tokens in and 1,000 out, scaled by the tokenizer factor', () => {
    expect(meetingCost({ id: 'x', inPerM: 0.05, outPerM: 0.4 })).toBeCloseTo(0.001, 6);
    expect(meetingCost({ id: 'x', inPerM: 0.1, outPerM: 0.5, tokenFactor: 1.3 })).toBeCloseTo(0.00221, 6);
  });

  test('costs read as plain money', () => {
    expect(formatMeetingCost(0.001)).toBe('about $0.001');
    expect(formatMeetingCost(0.00221)).toBe('about $0.002');
    expect(formatMeetingCost(0.0135)).toBe('about $0.01');
    expect(formatMeetingCost(0.034)).toBe('about $0.03');
    expect(formatMeetingCost(0.0004)).toBe('under $0.001');
  });

  test('dated model names match their family; unknown ones have no price', () => {
    expect(findPrice('openai', 'gpt-5-nano-2025-08-07')?.id).toBe('gpt-5-nano');
    expect(findPrice('openai', 'gpt-5-mini')?.id).toBe('gpt-5-mini');
    expect(findPrice('claude', 'claude-haiku-4-5-20251001')?.id).toBe('claude-haiku-4-5');
    expect(findPrice('openai', 'gpt-5')).toBeNull();
    expect(findPrice('groq', 'llama-3.3-70b-versatile')).toBeNull();
  });

  test('the cheapest model is the recommended one', () => {
    expect(cheapestModel('openai')?.id).toBe('gpt-5-nano');
    expect(cheapestModel('gemini')?.id).toBe('gemini-2.5-flash-lite');
    expect(cheapestModel('openrouter')?.id).toBe('openai/gpt-6-luna');
    expect(cheapestModel('ollama')).toBeNull();
  });

  test('the cost line names the cost, the cheapest choice and the date', () => {
    expect(costLine('openai', 'gpt-5-mini')).toBe(
      'About $0.005 for an hour-long meeting. Cheapest here: gpt-5-nano, about $0.001. Prices checked 30 November 2026.',
    );
    expect(costLine('openai', 'gpt-5-nano-2025-08-07')).toBe(
      'About $0.001 for an hour-long meeting, the cheapest here. Prices checked 30 November 2026.',
    );
    expect(costLine('openai', 'gpt-5')).toBe(
      'No price on file for this model. Cheapest here: gpt-5-nano, about $0.001. Prices checked 30 November 2026.',
    );
    expect(costLine('ollama', 'x')).toBeNull();
  });
});
