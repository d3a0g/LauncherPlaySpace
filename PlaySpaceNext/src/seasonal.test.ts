import {describe, expect, it} from 'vitest';
import {newYearGreeting, seasonalTheme, winterEnabled} from './seasonal';

describe('seasonal appearance', () => {
  it('uses the winter appearance from December 1 through February 28', () => {
    expect(winterEnabled('auto', new Date(2026, 10, 30, 23, 59))).toBe(false);
    expect(winterEnabled('auto', new Date(2026, 11, 1))).toBe(true);
    expect(winterEnabled('auto', new Date(2027, 0, 15))).toBe(true);
    expect(winterEnabled('auto', new Date(2027, 1, 28, 23, 59))).toBe(true);
    expect(winterEnabled('auto', new Date(2027, 2, 1))).toBe(false);
    expect(winterEnabled('auto', new Date(2028, 1, 29))).toBe(false);
  });

  it('shows the greeting only from December 30 through January 5', () => {
    expect(newYearGreeting(new Date(2026, 11, 29, 23, 59))).toBe(false);
    expect(newYearGreeting(new Date(2026, 11, 30))).toBe(true);
    expect(newYearGreeting(new Date(2027, 0, 1))).toBe(true);
    expect(newYearGreeting(new Date(2027, 0, 5, 23, 59))).toBe(true);
    expect(newYearGreeting(new Date(2027, 0, 6))).toBe(false);
  });

  it('honors explicit choices and handles profiles without a valid theme', () => {
    expect(winterEnabled('classic', new Date(2026, 11, 1))).toBe(false);
    expect(winterEnabled('winter', new Date(2027, 6, 1))).toBe(true);
    expect(seasonalTheme(undefined)).toBe('auto');
    expect(seasonalTheme('unsupported')).toBe('auto');
  });
});
