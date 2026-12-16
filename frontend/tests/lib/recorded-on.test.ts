import { describe, expect, it } from 'bun:test';
import { editThere, recordedOnLabel } from '../../src/lib/recordedOn';

describe('where a meeting was recorded', () => {
  it('names the device, and says what to do there', () => {
    expect(recordedOnLabel('iPhone')).toBe('Recorded on your iPhone');
    expect(editThere('Windows PC')).toBe('Recorded on your Windows PC. Edit it there.');
    expect(editThere('iPhone', 'Delete it')).toBe('Recorded on your iPhone. Delete it there.');
  });
  it('is honest when the device has not said what it is', () => {
    expect(recordedOnLabel('another device')).toBe('Recorded on another device');
  });
});
