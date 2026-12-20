import {useCallback, useEffect, useRef, useState, type ReactNode} from 'react';
import {ChevronDown, Database, RefreshCw, ShieldCheck, Trash2, X} from 'lucide-react';
import {desktop} from './api';
import {analyticsCommand, observeActivity, observeErrors, track, type AnalyticsStatus} from './analytics';
import {bilingual as b} from './diagnosticsText';
import './analytics-privacy.scss';

const pages = {library: 'library_opened', mods: 'workshop_opened', performance: 'performance_opened',
  doctor: 'doctor_opened', settings: 'settings_opened'} as const;
type PrivacyCommand = Parameters<typeof analyticsCommand>[0];

function failure(problem: unknown) {
  switch (problem instanceof Error ? problem.message : problem) {
    case 'analytics_not_configured':
      return b('В этой сборке нет адреса сервера аналитики.', 'This build has no analytics server address.');
    case 'analytics_storage':
      return b('Не удалось обновить настройки на этом компьютере. Проверьте доступ к профилю.',
        'Could not update local settings. Check your profile permissions.');
    case 'analytics_unavailable':
      return b('Сервис недоступен. Проверьте подключение и повторите попытку.',
        'Service unavailable. Check your connection and try again.');
    case 'analytics_identity_conflict':
      return b('Сервер отклонил идентификатор. Статистика выключена. Сначала попробуйте удалить данные с сервера. После сброса ID удалить старые данные из лаунчера уже не получится.',
        'The server rejected this ID. Analytics is off. Try deleting your data from the server first. After resetting the ID, you can no longer delete the old data from the launcher.');
    default:
      return b('Операция не выполнена. Обновите состояние и повторите попытку.',
        'Operation failed. Refresh the status and try again.');
  }
}

export function useAnalytics(ready: boolean, page: string, inPrivacy: boolean) {
  const [status, setStatus] = useState<AnalyticsStatus>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<unknown>();
  const [notice, setNotice] = useState('');
  const pending = useRef(false);
  const startup = useRef<boolean | undefined>(undefined);
  const lastView = useRef<string | null>(null);

  const run = useCallback(async (command: PrivacyCommand) => {
    if (!desktop || pending.current) return;
    pending.current = true;
    setBusy(true); setProblem(undefined); setNotice('');
    try {
      const result = await analyticsCommand(command);
      if (startup.current === undefined) startup.current = result.enabled && result.decided && command.type === 'status';
      setStatus(result);
      if (command.type !== 'status') setNotice(command.type);
    } catch (error) {
      // Deletion can switch telemetry off before the remote request fails.
      if (command.type !== 'status') {
        try { setStatus(await analyticsCommand({type: 'status'})); }
        catch { setStatus(undefined); }
      }
      setProblem(error ?? 'analytics_unavailable');
    } finally { pending.current = false; setBusy(false); }
  }, []);
  useEffect(() => { void run({type: 'status'}); }, [run]);
  useEffect(() => { if (inPrivacy) void run({type: 'status'}); }, [inPrivacy, run]);
  useEffect(() => {
    if (!ready || !status || lastView.current === page) return;
    if (lastView.current === null && startup.current) track('app_ready');
    lastView.current = page;
    if (Object.hasOwn(pages, page)) track(pages[page as keyof typeof pages]);
  }, [ready, page, status]);
  useEffect(() => { if (status?.enabled) return observeActivity(); }, [status?.enabled]);
  useEffect(() => { if (status?.enabled && status.errors) return observeErrors(); }, [status?.enabled, status?.errors]);

  return {status, busy, run, error: problem ? failure(problem) : '', notice};
}

type Privacy = ReturnType<typeof useAnalytics>;

function PrivacyDialog({heading, close, children}: {heading: string; close: () => void; children: ReactNode}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return <dialog className="privacy-dialog" ref={ref} aria-labelledby="privacy-title"
    onCancel={event => {event.preventDefault(); close();}}>
    <header>
      <span className="privacy-badge"><ShieldCheck size={18}/>{b('Конфиденциальность', 'Privacy')}</span>
      <button type="button" className="privacy-close" onClick={close} aria-label={b('Закрыть', 'Close')}><X size={19}/></button>
    </header>
    <h2 id="privacy-title">{heading}</h2>
    {children}
  </dialog>;
}

function DataPolicy({compact = false}: {compact?: boolean}) {
  return <details className="privacy-policy">
    <summary><ChevronDown size={16}/>{compact ? b('Подробнее', 'Learn more') :
      b('Состав данных и политика конфиденциальности', 'Data fields and privacy policy')}</summary>
    <div>
      <h3>{b('Что получает PlaySpace', 'What PlaySpace receives')}</h3>
      <p>{b('После согласия лаунчер создаёт случайный идентификатор установки. Он связывает события одной установки, поэтому данные псевдонимизированы. Мы не определяем личность и не создаём отпечаток устройства.',
        'After consent, PlaySpace creates a random installation ID. Events from one installation can be linked, so the data is pseudonymous. We do not identify you or fingerprint your device.')}</p>
      <ul>
        <li>{b('Идентификаторы установки, сессии и события, тип и версия события, версия PlaySpace и время UTC. В пакете есть хеш отдельного ключа для удаления данных.',
          'Installation, session and event IDs, event type and version, PlaySpace version and UTC time. Batches include a hash of a separate data deletion key.')}</li>
        <li>{b('Первое появление установки, время запуска, длительность и активность сессии, посещение разделов, использование функций, результаты запуска игр и обновлений.',
          'First appearance of the installation, startup time, session length and activity, sections visited, feature use, game launch and update outcomes.')}</li>
        <li>{b('Только с отдельного разрешения — категория технической ошибки или сбоя и код компонента. Без текста ошибок, журналов и дампов.',
          'Only with separate permission, the technical error or crash category and affected component code. No exception messages, logs or dumps.')}</li>
      </ul>
      <p>{b('Названия игр, содержимое файлов, пути, имена пользователей и идентификаторы оборудования не отправляются. IP-адреса не сохраняются в базе аналитики.',
        'No game titles, file contents, paths, usernames or hardware IDs are sent. The analytics database does not store IP addresses.')}</p>
      <h3>{b('Хранение и отзыв согласия', 'Retention and withdrawal')}</h3>
      <p>{b('События передаются в фоне на сервер PlaySpace. Локальная очередь ограничена 512 событиями, 512 КБ и семью днями. На сервере события хранятся до 90 дней, сводные показатели — до 24 месяцев.',
        'Events are sent to PlaySpace in the background. The local queue is limited to 512 events, 512 KB and seven days. The server keeps events for up to 90 days and aggregate statistics for up to 24 months.')}</p>
      <p>{b('В настройках конфиденциальности можно отключить отправку и очистить очередь. Для удаления ранее отправленных данных нужен ключ из этого профиля. Удалите их до сброса идентификатора.',
        'Disable sharing and clear the queue in Privacy settings. Deleting previously sent data requires the key in this profile. Delete that data before resetting the ID.')}</p>
    </div>
  </details>;
}

export function AnalyticsConsent({privacy}: {privacy: Privacy}) {
  const [errors, setErrors] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const {status, busy, run, error} = privacy;
  if (!status || status.decided || dismissed) return null;
  return <PrivacyDialog heading={b('Помогите сделать PlaySpace лучше', 'Help improve PlaySpace')}
    close={() => setDismissed(true)}>
    <p>{b('Разрешите отправлять обезличенную статистику использования лаунчера и технические сведения об ошибках. Это поможет нам улучшать производительность, исправлять проблемы и развивать востребованные функции.',
      'Allow us to collect pseudonymous usage statistics and technical error reports. This helps us improve performance, fix issues and build the features you need.')}</p>
    <label className="privacy-diagnostics">
      <input type="checkbox" checked={errors} disabled={busy} onChange={event => setErrors(event.target.checked)}/>
      {b('Также отправлять отчёты об ошибках', 'Also share error reports')}
    </label>
    <p className="privacy-hint">{b('События связаны случайным ID установки. Отказ не ограничит функции лаунчера.',
      'A random installation ID links your events. Declining keeps every feature available.')}</p>
    {!status.configured && <p className="privacy-hint">{b('Сервер в этой сборке не настроен. События останутся на этом устройстве.',
      'This build has no server configured. Events will remain on this device.')}</p>}
    <DataPolicy compact/>
    {error && <p role="alert">{error}</p>}
    <div className="privacy-choice">
      <button type="button" className="button" disabled={busy} onClick={() => void run({type: 'consent', enabled: false, errors: false})}>
        {b('Отказаться', 'Decline')}</button>
      <button type="button" className="button" disabled={busy} onClick={() => void run({type: 'consent', enabled: true, errors})}>
        {b('Разрешить', 'Allow')}</button>
    </div>
  </PrivacyDialog>;
}

export function AnalyticsSettings({privacy, offline}: {privacy: Privacy; offline: boolean}) {
  const {status, busy, run, error, notice} = privacy;
  const [confirmation, setConfirmation] = useState<'reset_id' | 'delete_data'>();
  const deleting = confirmation === 'delete_data';
  const refresh = <button type="button" className="button" disabled={!desktop || busy}
    onClick={() => void run({type: 'status'})}><RefreshCw size={14}/>{b('Обновить', 'Refresh')}</button>;
  const message = notice === 'reset_id' ? b('Идентификатор сброшен.', 'Installation ID reset.') :
    notice === 'delete_data' ? b('Данные удалены. Сбор статистики отключён.', 'Data deleted. Usage statistics are off.') :
    notice === 'clear_queue' ? b('Очередь очищена.', 'Queue cleared.') :
    notice === 'consent' ? b('Выбор сохранён.', 'Preferences saved.') : '';
  return <div className="settings-stack privacy-settings">
    <section className="settings-sheet" aria-busy={busy}>
      <header className="settings-sheet-heading"><ShieldCheck size={20}/>
        <h2>{b('Аналитика и диагностика', 'Analytics and diagnostics')}</h2>
      </header>
      {!status && <div className="settings-row"><span>{!desktop ? b('Доступно в настольном приложении.', 'Available in the desktop app.') :
        busy ? b('Загрузка…', 'Loading…') : b('Не удалось получить состояние.', 'Status unavailable.')}</span>{desktop && refresh}</div>}
      {status && <>
        <label className="settings-row">
          <span><strong>{b('Статистика использования', 'Usage statistics')}</strong>
            <small>{b('Отключение остановит отправку и очистит очередь. Все функции останутся доступны.',
              'Turning this off stops sharing and clears the queue. All features remain available.')}</small></span>
          <input type="checkbox" className="switch" checked={status.enabled} disabled={busy}
            onChange={event => void run({type: 'consent', enabled: event.target.checked, errors: false})}/>
        </label>
        <label className="settings-row">
          <span><strong>{b('Отчёты об ошибках', 'Error reports')}</strong>
            <small>{b('Только код и компонент. Для отчётов нужно включить статистику.',
              'Code and component only. Requires usage statistics.')}</small></span>
          <input type="checkbox" className="switch" checked={status.errors} disabled={!status.enabled || busy}
            onChange={event => void run({type: 'consent', enabled: true, errors: event.target.checked})}/>
        </label>
      </>}
      {error && <p role="alert">{error}</p>}
      <DataPolicy/>
    </section>
    {status && <section className="settings-sheet">
      <header className="settings-sheet-heading"><Database size={19}/><h2>{b('Управление данными', 'Data controls')}</h2></header>
      <div className="settings-row">
        <span><strong>{b('События в локальной очереди', 'Locally queued events')} · {status.queued}</strong>
          <small>{!status.configured ? b('Сервер в этой сборке не настроен. Отправка и удаление на сервере недоступны.',
            'No server is configured in this build. Sending and remote deletion are unavailable.') :
            offline ? b('Включён офлайн-режим.', 'Offline mode is on.') :
              b('Размер очереди ограничен. Старые события удаляются автоматически.', 'The queue is limited. Old events expire automatically.')}</small></span>
        <div className="settings-actions">{refresh}
          <button type="button" className="button" disabled={busy || !status.queued} onClick={() => void run({type: 'clear_queue'})}>
            {b('Очистить очередь', 'Clear queue')}</button></div>
      </div>
      <div className="settings-row">
        <span><strong>{b('Идентификатор установки', 'Installation ID')}</strong>
          <small className="privacy-id">{status.installationId ?? b('Не создан', 'Not created')}</small></span>
        <button type="button" className="button" disabled={busy || !status.installationId} onClick={() => setConfirmation('reset_id')}>
          {b('Сбросить ID', 'Reset ID')}</button>
      </div>
      <div className="settings-row">
        <span><strong>{b('Данные на сервере', 'Server data')}</strong>
          <small>{b('Удаление отключит статистику. Его нельзя отменить.', 'Deletion disables statistics and cannot be undone.')}</small></span>
        <button type="button" className="button privacy-danger" disabled={busy || !status.installationId || !status.configured || offline}
          onClick={() => setConfirmation('delete_data')}><Trash2 size={15}/>{b('Удалить данные', 'Delete data')}</button>
      </div>
    </section>}
    {message && <p role="status">{message}</p>}
    {confirmation && <PrivacyDialog heading={deleting ? b('Удалить данные с сервера?', 'Delete data from the server?') :
      b('Сбросить идентификатор?', 'Reset installation ID?')} close={() => setConfirmation(undefined)}>
      <p>{deleting ? b('Связанные с этой установкой данные будут удалены. Локальная очередь очистится, а отправка остановится до нового согласия.',
        'Data linked to this installation will be deleted. The local queue will be cleared and sharing will stop until you consent again.') :
        b('Прежний ключ и очередь будут удалены. Данные на сервере останутся, но удалить их со старым ID уже не получится. Если хотите их удалить, сначала выберите «Удалить данные».',
          'The old key and queue will be lost. Previously sent data will remain on the server and you will no longer be able to delete it. To remove it, choose “Delete data” first.')}</p>
      <div className="privacy-choice">
        <button type="button" className="button" onClick={() => setConfirmation(undefined)}>{b('Отмена', 'Cancel')}</button>
        <button type="button" className="button privacy-danger" onClick={() => {setConfirmation(undefined); void run({type: confirmation});}}>
          {deleting ? b('Удалить безвозвратно', 'Delete permanently') : b('Сбросить ID', 'Reset ID')}</button>
      </div>
    </PrivacyDialog>}
  </div>;
}
