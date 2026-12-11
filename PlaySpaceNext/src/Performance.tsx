import {useEffect, useState} from 'react';
import {open} from '@tauri-apps/plugin-dialog';
import {Activity, Bell, FlaskConical, Gauge, History, Settings2, Stethoscope} from 'lucide-react';
import {desktop, request} from './api';
import {DiagnosticEmpty, NoticeText, SensorValue, useRefresh} from './DiagnosticsUi';
import {ActiveSessions, PerformanceLive} from './PerformanceLive';
import {GamePicker, PerformanceHistory} from './PerformanceHistory';
import {performanceRequest, primaryGpu, type LiveData, type Notice, type SessionList,
  type Settings, type SettingsView} from './diagnosticsApi';
import {bilingual as b, diagnosticError, diagnosticLabel as label, metric, timestamp} from './diagnosticsText';
import type {Game} from './types';
import './diagnostics.scss';

export type PerformanceTab = 'live' | 'history' | 'benchmark' | 'settings';

export function Performance({games, game, initial, onDoctor, onGraphics}: {
  games: Game[]; game: string; initial: PerformanceTab; onDoctor: () => void; onGraphics: (id: string) => void;
}) {
  const [tab, setTab] = useState(initial);
  const [options, setOptions] = useState<SettingsView>();
  const [error, setError] = useState('');
  useEffect(() => {
    if (!desktop) return;
    let mounted = true;
    void performanceRequest<SettingsView>('settings').then(result => { if (mounted) setOptions(result); })
      .catch(error => { if (mounted) setError(diagnosticError(error)); });
    return () => { mounted = false; };
  }, []);
  const tabs = [
    {id: 'live', name: b('Мониторинг', 'Live'), icon: Activity},
    {id: 'history', name: b('История', 'History'), icon: History},
    {id: 'benchmark', name: b('Бенчмарк', 'Benchmark'), icon: FlaskConical},
    {id: 'settings', name: b('Настройки записи', 'Recording settings'), icon: Settings2},
  ] as const;
  if (!desktop) return <DiagnosticEmpty>{b('Мониторинг доступен в настольной версии для Windows.', 'Monitoring is available in the Windows desktop app.')}</DiagnosticEmpty>;
  return <section className="diag-stack" aria-label="PlaySpace Performance">
    <nav className="workspace-tabs" aria-label="Performance">
      {tabs.map(item => <button key={item.id} className={tab === item.id ? 'selected' : ''}
        aria-current={tab === item.id ? 'page' : undefined} onClick={() => setTab(item.id)}>
        <item.icon size={16}/> {item.name}</button>)}
    </nav>
    {error && <NoticeText error>{error}</NoticeText>}
    {!options && !error && <NoticeText>{b('Загрузка настроек мониторинга…', 'Loading monitoring settings…')}</NoticeText>}
    {tab === 'live' && options && <>
      <RecentSessions onHistory={() => setTab('history')}/>
      <PerformanceLive options={options.settings} onDoctor={onDoctor}/>
    </>}
    {tab === 'history' && <PerformanceHistory games={games} initialGame={game} onGraphics={onGraphics}/>}
    {tab === 'benchmark' && options && <Benchmark games={games} initialGame={game} options={options}/>}
    {tab === 'settings' && options && <PerformanceSettings key={JSON.stringify(options.settings)}
      current={options} onChange={setOptions} onDoctor={onDoctor}/>}
  </section>;
}

function RecentSessions({onHistory}: {onHistory: () => void}) {
  const [recent, setRecent] = useState<SessionList>();
  useEffect(() => {
    let mounted = true;
    void performanceRequest<SessionList>('sessions', {limit: 3}).then(result => {
      if (mounted) setRecent(result);
    }).catch(() => {});
    return () => { mounted = false; };
  }, []);
  if (!recent?.sessions.length) return null;
  return <section className="diag-panel">
    <div className="diag-header"><h2>{b('Последние записи', 'Recent recordings')}</h2>
      <button className="button" onClick={onHistory}>{b('Показать историю', 'Show history')}</button></div>
    <ul className="diag-rows">{recent.sessions.slice(0, 3).map(session => <li key={session.id}>
      <strong>{session.gameName || label(session.kind)}</strong>
      <small>{timestamp(session.startedAt)} · {metric(session.frame?.averageFps, 'FPS')}</small>
    </li>)}</ul>
  </section>;
}

function Benchmark({games, initialGame, options}: {games: Game[]; initialGame: string; options: SettingsView}) {
  const [game, setGame] = useState(initialGame || games[0]?.id || '');
  const [profiles, setProfiles] = useState<{id: string; name: string}[]>([]);
  const [profile, setProfile] = useState('');
  const [seconds, setSeconds] = useState('60'), [warmup, setWarmup] = useState('10');
  const [scene, setScene] = useState(''), [target, setTarget] = useState('60');
  const [active, setActive] = useState<LiveData['active']>([]);
  const [running, setRunning] = useState<{id:string}[]>([]);
  const [error, setError] = useState(''), [pending, setPending] = useState(false);
  useEffect(() => {
    let mounted = true;
    setProfile(''); setProfiles([]);
    if (game) void request<typeof profiles>('workspace', {area: 'launch-profiles', action: 'get', id: game})
      .then(result => { if (mounted) setProfiles(result); }).catch(error => { if (mounted) setError(diagnosticError(error)); });
    return () => { mounted = false; };
  }, [game]);
  useRefresh(async () => {
    try {
      const current = await performanceRequest<LiveData>('activity');
      setActive(current.active.filter(item => item.kind === 'benchmark'));
      setRunning(current.running ?? []);
    } catch (error) { setError(diagnosticError(error)); }
  }, 1000);

  return <div className="diag-stack">
    {error && <NoticeText error>{error}</NoticeText>}
    <section className="diag-panel"><h2>{b('Бенчмарк игры', 'Game benchmark')}</h2>
      <p>{b('Повторите одну сцену вручную. После прогрева PlaySpace запишет выбранный интервал, а результат появится в истории.',
        'Repeat the same scene manually. PlaySpace records the selected interval after warm-up and saves the result in History.')}</p>
      {!options.settings.fps && <NoticeText>{b('Сбор FPS выключен. Бенчмарк запишет аппаратные показатели.', 'FPS collection is disabled. The benchmark will record hardware readings.')}</NoticeText>}
      {options.settings.fps && options.provider !== 'providerInstalled' && <NoticeText>{label(options.provider)}</NoticeText>}
      <form className="diag-stack" onSubmit={async event => {
        event.preventDefault(); setPending(true); setError('');
        try {
          await performanceRequest('benchmark', {id: game, launchProfile: profile, seconds: Number(seconds), warmup: Number(warmup),
            scene, targetFps: target ? Number(target) : null});
          const current = await performanceRequest<LiveData>('activity');
          setActive(current.active.filter(item => item.kind === 'benchmark'));
      setRunning(current.running ?? []);
        } catch (error) { setError(diagnosticError(error)); }
        finally { setPending(false); }
      }}>
        <div className="diag-form">
          <GamePicker games={games} value={game} onChange={setGame} all={false}/>
          <label className="diag-field">{b('Профиль запуска', 'Launch profile')}
            <select value={profile} onChange={event => setProfile(event.target.value)}>
              <option value="">{b('Обычный запуск', 'Standard launch')}</option>
              {profiles.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
            </select></label>
          <label className="diag-field">{b('Длительность, с', 'Duration, s')}<input type="number" min={10} max={600} required value={seconds} onChange={event => setSeconds(event.target.value)}/></label>
          <label className="diag-field">{b('Прогрев, с', 'Warm-up, s')}<input type="number" min={0} max={120} required value={warmup} onChange={event => setWarmup(event.target.value)}/></label>
          <label className="diag-field">{b('Игровая сцена', 'Test scene')}<input maxLength={120} value={scene} onChange={event => setScene(event.target.value)}/></label>
          <label className="diag-field">{b('Целевой FPS', 'Target FPS')}<input type="number" min={1} max={480} value={target} onChange={event => setTarget(event.target.value)}/></label>
        </div>
        <div className="diag-actions"><button className="button primary"
          disabled={!game || pending || !options.settings.monitoring || running.some(item => item.id === game) || active.some(item => item.gameId === game)}>
          <FlaskConical size={16}/> {b('Запустить бенчмарк', 'Run benchmark')}</button></div>
      </form>
    </section>
    <section className="diag-panel"><h2>{b('Активные бенчмарки', 'Active benchmarks')}</h2>
      <ActiveSessions active={active} stop={async session => {
        try { await performanceRequest('benchmarkStop', {session}); }
        catch (error) { setError(diagnosticError(error)); }
      }}/>
    </section>
  </div>;
}

function PerformanceSettings({current, onChange, onDoctor}: {current: SettingsView;
  onChange: (value: SettingsView) => void; onDoctor: () => void}) {
  const [draft, setDraft] = useState(current.settings);
  const [busy, setBusy] = useState(false), [error, setError] = useState(''), [message, setMessage] = useState('');
  const [clear, setClear] = useState(false);
  const toggles = [
    ['monitoring', b('Включить мониторинг', 'Enable monitoring')],
    ['recordSessions', b('Автоматически записывать игровые сессии', 'Record game sessions automatically')],
    ['fps', b('Собирать FPS через PresentMon', 'Collect FPS with PresentMon')],
    ['temperatures', b('Собирать температуры', 'Collect temperatures')],
    ['externalSensors', b('Читать датчики запущенного LibreHardwareMonitor', 'Read sensors from running LibreHardwareMonitor')],
    ['disks', b('Собирать активность накопителей', 'Collect disk activity')],
    ['heatNotices', b('Показывать предупреждения о температуре', 'Show temperature warnings')],
    ['launchNotices', b('Показывать проблемы запуска и резервного копирования', 'Show launch and backup issues')],
  ] as const;
  const selectors = [
    {field: 'sensorSeconds', label: b('Опрос датчиков, с', 'Sensor interval, s'), values: [1, 2, 5, 10]},
    {field: 'graphSeconds', label: b('Обновление графиков, с', 'Chart refresh, s'), values: [1, 2, 5, 10]},
    {field: 'retentionDays', label: b('Хранить историю, дней', 'Keep history, days'), values: [7, 30, 90, 365]},
    {field: 'storageMb', label: b('Лимит истории, МБ', 'History limit, MB'), values: [8, 32, 64, 128]},
  ] as const;
  async function run(action: () => Promise<void>) {
    setBusy(true); setError(''); setMessage('');
    try { await action(); } catch (error) { setError(diagnosticError(error)); }
    finally { setBusy(false); }
  }
  return <div className="diag-stack">
    {error && <NoticeText error>{error}</NoticeText>}
    {message && <NoticeText>{message}</NoticeText>}
    {current.settingsError && <NoticeText error>{b('Файл настроек повреждён. Используются исходные значения.', 'The settings file is damaged. Defaults are in use.')}</NoticeText>}
    <section className="diag-panel"><h2>{b('Сбор и хранение', 'Collection and storage')}</h2>
      <p>{b('Измерения хранятся в этом профиле Windows. Автоматическую запись и FPS можно включить независимо.', 'Measurements stay in this Windows profile. Automatic recording and FPS can be enabled independently.')}</p>
      <div className="diag-toggles">{toggles.map(([field, text]) => <label key={field} className="native-toggle">
        <input type="checkbox" checked={draft[field]} onChange={event => setDraft({...draft, [field]: event.target.checked})}/>{text}
      </label>)}</div>
      <div className="diag-form">
        {selectors.map(({field, label, values}) => <label className="diag-field" key={field}>{label}
          <select value={draft[field]} onChange={event => setDraft({...draft, [field]: Number(event.target.value)})}>
            {values.map(value => <option key={value} value={value}>{value}</option>)}
          </select></label>)}
        <label className="diag-field">{b('Если сборщик FPS недоступен', 'When FPS capture is unavailable')}
          <select value={draft.unavailable} onChange={event => setDraft({...draft, unavailable: event.target.value as Settings['unavailable']})}>
            <option value="explain">{b('Записать и показать причину', 'Record and show the reason')}</option>
            <option value="continue">{b('Продолжить запись', 'Continue recording')}</option>
          </select></label>
      </div>
      <div className="diag-actions">
        <button className="button primary" disabled={busy} onClick={() => void run(async () => {
          onChange(await performanceRequest<SettingsView>('configure', {settings: draft}));
          setMessage(b('Настройки сохранены', 'Settings saved'));
        })}>{b('Сохранить настройки', 'Save settings')}</button>
      </div>
    </section>
    <section className="diag-panel"><h2>PresentMon {current.providerVersion}</h2>
      <p>{label(current.provider)} · {b('Выберите официальный консольный EXE для Windows x64.', 'Choose the official Windows x64 console EXE.')}</p>
      <div className="diag-actions">
        <button className="button" disabled={busy} onClick={() => void run(async () => {
          await performanceRequest('providerOpen');
        })}>{b('Открыть выпуск PresentMon', 'Open PresentMon release')}</button>
        <button className="button" disabled={busy} onClick={() => void run(async () => {
          const path = await open({multiple: false, filters: [{name: 'Windows EXE', extensions: ['exe']}]});
          if (typeof path === 'string') onChange(await performanceRequest<SettingsView>('providerInstall', {path}));
        })}>{b('Подключить EXE', 'Connect EXE')}</button>
      </div>
    </section>
    <section className="diag-panel"><h2>{b('История и диагностика', 'History and diagnosis')}</h2>
      <div className="diag-actions">
        <button className="button" onClick={onDoctor}><Stethoscope size={16}/> {b('Открыть Doctor', 'Open Doctor')}</button>
        <button className="button" disabled={busy} onClick={() => setClear(true)}>{b('Очистить историю сессий', 'Clear session history')}</button>
      </div>
      {clear && <div className="diag-confirm">
        <p>{b('Подтвердите удаление всех сохранённых измерений.', 'Confirm deletion of all saved recordings.')}</p>
        <button className="button" disabled={busy} onClick={() => void run(async () => {
          await performanceRequest('historyClear', {confirmed: true}); setClear(false);
          setMessage(b('История очищена', 'History cleared'));
        })}>{b('Подтвердить удаление', 'Confirm deletion')}</button>
        <button className="button" onClick={() => setClear(false)}>{b('Отмена', 'Cancel')}</button>
      </div>}
    </section>
  </div>;
}

export function GamePerformance({game, onOpen, onDoctor, onBenchmark}: {
  game: Game; onOpen: () => void; onDoctor: () => void; onBenchmark: () => void;
}) {
  const [latest, setLatest] = useState<SessionList>();
  useEffect(() => {
    let mounted = true;
    void performanceRequest<SessionList>('sessions', {id: game.id, limit: 1})
      .then(value => { if (mounted) setLatest(value); }).catch(() => {});
    return () => { mounted = false; };
  }, [game.id]);
  const s = latest?.sessions[0];
  const gpu = s && primaryGpu(s);
  return <section className="diag-panel game-performance">
    <div className="diag-header"><h3><Gauge size={17}/> Performance</h3>
      <div className="diag-actions"><button className="button" onClick={onOpen}>{b('История и сравнение', 'History and comparison')}</button>
        <button className="button" onClick={onDoctor}>Doctor</button>
        <button className="button" onClick={onBenchmark}>{b('Бенчмарк', 'Benchmark')}</button></div>
    </div>
    {s ? <>
      <p className="diag-muted">{timestamp(s.startedAt)} · {s.launchProfile || b('Обычный запуск', 'Standard launch')} · {label(s.status)}</p>
      <div className="diag-stats">
        <SensorValue label={b('Средний FPS', 'Average FPS')} value={metric(s.frame?.averageFps, 'FPS')}/>
        <SensorValue label="1% Low" value={metric(s.frame?.low1, 'FPS')}/>
        <SensorValue label={b('Средняя температура GPU', 'Average GPU temperature')} value={metric(gpu?.temp.average, '°C')}/>
      </div>
    </> : <p className="diag-muted">{b('Сохранённых измерений пока нет.', 'No recorded measurements yet.')}</p>}
  </section>;
}

export function DiagnosticNotifications() {
  const [notices, setNotices] = useState<Notice[]>([]);
  const [open, setOpen] = useState(false), [read, setRead] = useState('');
  useRefresh(async () => {
    try {
      const current = await performanceRequest<LiveData>('activity');
      if (current.notices.at(-1)?.id !== notices.at(-1)?.id) setNotices(current.notices);
    } catch { /* The local launcher remains usable while the tool is unavailable. */ }
  }, 6000, desktop);
  if (!notices.length) return null;
  const unread = notices.at(-1)?.id !== read;
  return <div className="diag-notifications">
    <button aria-expanded={open} aria-label={b('Уведомления диагностики', 'Diagnostic notifications')}
      onClick={() => { setOpen(!open); setRead(notices.at(-1)?.id ?? ''); }}><Bell size={18}/>{unread && <span className="status-dot"/>}</button>
    {open && <div className="diag-notification-menu" aria-label={b('Уведомления диагностики', 'Diagnostic notifications')}>
      <ul className="diag-rows">{notices.slice(-8).reverse().map(notice => <li key={notice.id}>
        <strong>{label(notice.kind)}</strong><small>{timestamp(notice.at)}{notice.gameName ? ' · ' + notice.gameName : ''}</small>
      </li>)}</ul>
    </div>}
  </div>;
}
