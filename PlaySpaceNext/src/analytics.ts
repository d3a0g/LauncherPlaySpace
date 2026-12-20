import {invoke, isTauri} from '@tauri-apps/api/core';

// The native process owns identity, consent, session timestamps, launch verification,
// diagnostics, queue persistence and transport. Only event names cross this bridge.
const uiEvents = [
  'app_ready', 'library_opened', 'workshop_opened', 'performance_opened',
  'doctor_opened', 'settings_opened', 'game_import_completed',
  'mod_install_completed', 'mod_install_failed', 'mod_build_exported', 'mod_build_imported',
  'performance_comparison_opened', 'backup_created', 'backup_restored',
  'update_available', 'update_started', 'update_failed',
  'theme_changed', 'live_design_applied', 'application_error',
] as const;
type UiEvent = typeof uiEvents[number];
export interface AnalyticsStatus {
  decided: boolean;
  enabled: boolean;
  errors: boolean;
  configured: boolean;
  queued: number;
  installationId: string | null;
}

type Command =
  | {type: 'status' | 'clear_queue' | 'delete_data' | 'reset_id'}
  | {type: 'consent'; enabled: boolean; errors: boolean};

let usage = false, diagnostics = false, revision = 0, generation = 0;

export async function analyticsCommand(command: Command): Promise<AnalyticsStatus> {
  if (!isTauri()) throw Error('analytics_unavailable');
  const current = ++revision;
  if (command.type === 'consent' || command.type === 'delete_data' || command.type === 'reset_id') {
    // Suppress events immediately, including completions from a previous identity.
    usage = diagnostics = false;
    generation++;
  }
  const status = command.type === 'consent'
    ? await invoke<AnalyticsStatus>('analytics_consent', {enabled: command.enabled, errors: command.enabled && command.errors})
    : await invoke<AnalyticsStatus>('analytics_' + command.type);
  if (current === revision) {
    usage = status.decided === true && status.enabled === true;
    diagnostics = usage && status.errors === true;
  }
  return status;
}

export function track(event: UiEvent) {
  if (!usage || !uiEvents.includes(event) || (event === 'application_error' && !diagnostics)) return;
  void invoke('analytics_track', {event}).catch(() => { /* Never block a launcher action. */ });
}

// Capture the permission boundary, never retain an action, game ID, user input or error payload.
export function actionTracker() {
  const started = generation;
  const permitted = usage;
  return (event: UiEvent) => { if (permitted && started === generation) track(event); };
}

// Called by NativeTools only for a user-initiated IPC call, before refreshing the view.
// The operation result stays local. A preview, an empty plan or a cancellation is not a success.
export async function runToolAction<T>(operation: string, action: unknown, run: () => Promise<T>): Promise<T> {
  if (!usage || !['saves', 'mods', 'app_update'].includes(operation)) return run();
  const report = actionTracker();
  const update = operation === 'app_update' && action === 'install';
  const mod = operation === 'mods' && (action === 'install' || action === 'import' || action === 'build_install');
  if (update) report('update_started');
  let result: T;
  try {
    result = await run();
  } catch (error) {
    if (error !== 'Cancelled' && !(error instanceof Error && error.message === 'Cancelled')) {
      if (update) report('update_failed');
      if (mod) report('mod_install_failed');
    }
    throw error;
  }
  const info = result as {installed?: number; available?: boolean} | null;
  if (operation === 'saves') {
    if (action === 'create') report('backup_created');
    if (action === 'restore') report('backup_restored');
  }
  if (operation === 'app_update' && action === 'check' && info?.available === true) report('update_available');
  if (operation === 'mods' && action === 'build_export') report('mod_build_exported');
  if (mod && (info?.installed ?? 0) > 0) {
    report('mod_install_completed');
    if (action === 'build_install') report('mod_build_imported');
  }
  return result;
}

export function observeActivity() {
  let last = -Infinity;
  // Never inspect keys, pointer positions or the target element. This native signal
  // is only used to suppress heartbeats while the window has been idle.
  function activity(event: Event) {
    if (!usage || !event.isTrusted || document.visibilityState !== 'visible') return;
    const now = performance.now();
    if (now - last < 60_000) return;
    last = now;
    void invoke('analytics_activity').catch(() => {});
  }
  const names = ['pointerdown', 'pointermove', 'keydown', 'wheel'];
  for (const name of names) window.addEventListener(name, activity, {passive: true});
  return () => { for (const name of names) window.removeEventListener(name, activity); };
}

export function observeErrors() {
  function report() { track('application_error'); }
  window.addEventListener('error', report);
  window.addEventListener('unhandledrejection', report);
  return () => {
    window.removeEventListener('error', report);
    window.removeEventListener('unhandledrejection', report);
  };
}
