import {describe, expect, it, vi} from 'vitest';
import {diagnosticError, diagnosticLabel, metric} from './diagnosticsText';
import {gib, mib, primaryGpu, type Session} from './diagnosticsApi';

const locale = vi.hoisted(() => ({language: 'ru'}));
vi.mock('./i18n', () => ({currentLanguage: () => locale.language, t: (key: string) => key}));
vi.mock('./api', () => ({request: vi.fn()}));

describe('Performance and Doctor presentation', () => {
  it('preserves a missing sensor and renders a measured zero', () => {
    expect(metric(null, 'FPS')).toBe('—');
    expect(metric(Number.NaN, 'FPS')).toBe('—');
    expect(gib(undefined)).toBeNull();
    expect(gib(0)).toBe(0);
    expect(mib(2097152)).toBe(2);
    expect(metric(0, 'FPS')).toBe('0\u00a0FPS');
  });

  it('formats numbers and state labels in both languages', () => {
    locale.language = 'ru';
    expect(metric(7.5, 'GiB')).toBe('7,5\u00a0ГБ');
    expect(metric(8, 'MiB')).toBe('8\u00a0МБ');
    expect(metric(1.5, 'MiB/s')).toBe('1,5\u00a0МБ/с');
    expect(diagnosticLabel('permission')).toBe('Требуется доступ');
    locale.language = 'en';
    expect(metric(7.5, 'GiB')).toBe('7.5\u00a0GB');
    expect(metric(8, 'MiB')).toBe('8\u00a0MB');
    expect(metric(1.5, 'MiB/s')).toBe('1.5\u00a0MB/s');
    expect(diagnosticLabel('permission')).toBe('Permission required');
  });

  it('keeps actionable errors distinct from unavailable readings', () => {
    locale.language = 'en';
    expect(diagnosticError('providerRejected')).toBe('PresentMon hash or location failed verification');
    expect(diagnosticError(new Error('Choose a new file name for the export'))).toBe('Choose a new file name');
  });

  it('omits a single GPU summary when multiple adapters are present', () => {
    const first = {key: 'first'};
    const second = {key: 'second'};
    const readings = {gpus: [first, second]};
    const one = {hardware: {gpus: [first]}, totals: readings} as Session;
    const two = {hardware: {gpus: [first, second]}, totals: readings} as Session;
    expect(primaryGpu(one)).toBe(first);
    expect(primaryGpu(two)).toBeUndefined();
  });
});
