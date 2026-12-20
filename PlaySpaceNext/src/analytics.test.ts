import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import type {AnalyticsStatus} from './analytics';
const ipc = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({isTauri: () => true, invoke: ipc}));
const active: AnalyticsStatus = {enabled: true, decided: true, errors: false, configured: true,
  installationId: '00000000-0000-4000-8000-000000000001', queued: 0};
const off = {...active, enabled: false, installationId: null};
beforeEach(() => {
  vi.resetModules();
  ipc.mockReset().mockResolvedValue(undefined);
});
afterEach(() => vi.unstubAllGlobals());

describe('analytics consent boundary', () => {
  it('sends nothing before consent, after decline, or for work started before consent', async () => {
    const {track, actionTracker, analyticsCommand} = await import('./analytics');
    track('app_ready');
    expect(ipc).not.toHaveBeenCalled();
    ipc.mockResolvedValueOnce(off);
    await analyticsCommand({type: 'consent', enabled: false, errors: true});
    expect(ipc).toHaveBeenCalledWith('analytics_consent', {enabled: false, errors: false});
    track('library_opened');
    const before = actionTracker();
    ipc.mockResolvedValueOnce(active);
    await analyticsCommand({type: 'consent', enabled: true, errors: false});
    before('game_import_completed');
    track('application_error');
    track('https://invalid.example/input' as never);
    expect(ipc).toHaveBeenCalledTimes(2);
    track('library_opened');
    expect(ipc).toHaveBeenLastCalledWith('analytics_track', {event: 'library_opened'});
  });
  it('revokes immediately despite pending IPC and drops completions from a previous identity', async () => {
    const {track, actionTracker, analyticsCommand} = await import('./analytics');
    ipc.mockResolvedValueOnce({...active, errors: true});
    await analyticsCommand({type: 'status'});
    track('application_error');
    const before = actionTracker();
    ipc.mockResolvedValueOnce(off);
    const revoking = analyticsCommand({type: 'consent', enabled: false, errors: false});
    track('application_error');
    track('library_opened');
    await revoking;
    ipc.mockResolvedValueOnce(active);
    await analyticsCommand({type: 'consent', enabled: true, errors: false});
    before('live_design_applied');
    const old = actionTracker();
    ipc.mockResolvedValueOnce(active);
    await analyticsCommand({type: 'reset_id'});
    old('theme_changed');
    expect(ipc.mock.calls.filter(([cmd]) => cmd === 'analytics_track')).toEqual([
      ['analytics_track', {event: 'application_error'}],
    ]);
  });
  it('does not re-enable collection on stale reads or failed deletion', async () => {
    const {track, analyticsCommand} = await import('./analytics');
    let resolve!: (value: AnalyticsStatus) => void;
    ipc.mockReturnValueOnce(new Promise<AnalyticsStatus>(done => {resolve = done;}));
    const read = analyticsCommand({type: 'status'});
    ipc.mockResolvedValueOnce(off);
    await analyticsCommand({type: 'consent', enabled: false, errors: false});
    resolve(active); await read;
    track('app_ready');
    ipc.mockResolvedValueOnce(active);
    await analyticsCommand({type: 'status'});
    ipc.mockRejectedValueOnce('analytics_unavailable');
    await expect(analyticsCommand({type: 'delete_data'})).rejects.toBe('analytics_unavailable');
    track('library_opened');
    expect(ipc.mock.calls.map(call => call[0])).toEqual(['analytics_status','analytics_consent','analytics_status','analytics_delete_data']);
  });
  it('throttles trusted visible activity and sends no event content or keystrokes', async () => {
    const {observeActivity, analyticsCommand, observeErrors} = await import('./analytics');
    const events = new Map<string, (e: unknown) => void>();
    vi.stubGlobal('document', {visibilityState: 'hidden'});
    vi.stubGlobal('window', {
      addEventListener: (key: string, handler: (e: unknown) => void) => events.set(key, handler),
      removeEventListener: (key: string) => events.delete(key),
    });
    let now = 0;
    vi.stubGlobal('performance', {now: () => now});
    ipc.mockResolvedValueOnce({...active, errors: true});
    await analyticsCommand({type: 'status'});
    const stop = observeActivity(), stopErrors = observeErrors();
    const keyboard = events.get('keydown')!;
    keyboard({isTrusted: true, key: 'secret'});
    vi.stubGlobal('document', {visibilityState: 'visible'});
    keyboard({isTrusted: false, key: 'secret'});
    keyboard({isTrusted: true, key: 'secret'});
    now = 59999;
    keyboard({isTrusted: true, key: 'secret'});
    now = 60000;
    keyboard({isTrusted: true, key: 'secret'});
    events.get('error')!({message: 'C:/Users/name/Games/example.exe'});
    stop(); stopErrors();
    expect(events.size).toBe(0);
    expect(ipc.mock.calls.slice(1)).toEqual([
      ['analytics_activity'], ['analytics_activity'], ['analytics_track', {event: 'application_error'}],
    ]);
  });
});

describe('observed tool actions', () => {
  it('only reports completed work, not previews, empty plans or cancelled operations', async () => {
    const {runToolAction, analyticsCommand} = await import('./analytics');
    ipc.mockResolvedValueOnce(active);
    await analyticsCommand({type: 'status'});
    const ok = async () => ({installed: 1, path: 'example.exe'});
    await runToolAction('mods', 'inspect', ok);
    await runToolAction('mods', 'build_plan', ok);
    await runToolAction('mods', 'install', async () => ({installed: 0}));
    await runToolAction('mods', 'build_install', ok);
    await runToolAction('mods', 'build_export', ok);
    await runToolAction('saves', 'create', ok);
    await runToolAction('saves', 'restore', ok);
    await expect(runToolAction('mods', 'import', async () => { throw 'Cancelled'; })).rejects.toBe('Cancelled');
    await expect(runToolAction('mods', 'install', async () => { throw 'invalid'; })).rejects.toBe('invalid');
    await runToolAction('app_update', 'check', async () => ({available: false}));
    await runToolAction('app_update', 'check', async () => ({available: true}));
    await expect(runToolAction('app_update', 'install', async () => { throw 'network'; })).rejects.toBe('network');
    expect(ipc.mock.calls.slice(1)).toEqual([
      'mod_install_completed', 'mod_build_imported', 'mod_build_exported', 'backup_created', 'backup_restored',
      'mod_install_failed', 'update_available', 'update_started', 'update_failed',
    ].map(event => ['analytics_track', {event}]));
  });
  it('an unavailable native queue never interrupts the launcher', async () => {
    const {runToolAction, analyticsCommand} = await import('./analytics');
    ipc.mockResolvedValueOnce(active);
    await analyticsCommand({type: 'status'});
    ipc.mockRejectedValue(new Error('offline'));
    const result = await runToolAction('mods', 'import', async () => ({installed: 3}));
    expect(result.installed).toBe(3);
  });
});
