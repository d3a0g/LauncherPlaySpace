import {useEffect, useState} from 'react';
import {open, save} from '@tauri-apps/plugin-dialog';
import {ArrowDownToLine, CheckCircle2, CircleAlert, ClipboardList, Stethoscope} from 'lucide-react';
import {desktop} from './api';
import {DiagnosticEmpty, ExportPreview, NoticeText, useRefresh} from './DiagnosticsUi';
import {GamePicker} from './PerformanceHistory';
import {doctorRequest, type DoctorHistory, type Finding, type FixPlan, type Report} from './diagnosticsApi';
import {bilingual as b, diagnosticError, diagnosticLabel as label, metric, timestamp} from './diagnosticsText';
import type {Game} from './types';

const mutations = ['clearCache', 'rebind', 'rebindUndo', 'restoreGraphics', 'undoGraphics', 'restoreSettings', 'webviewInstaller'];
const manualAdvice = ['reviewMemory', 'reviewCooling', 'reviewFreeSpace'];
const causes: Record<string, readonly [string, string]> = {
  executableMissing: ['Windows не нашла файл по сохранённому пути. Выберите актуальный EXE.',
    'Windows could not find the saved executable. Select its current location.'],
  pathInvalid: ['Путь в библиотеке не указывает на доступный исполняемый файл.',
    'The library entry does not point to an accessible executable.'],
  possibleGameEvent: ['Совпадение имени файла даёт повод проверить журнал. Полный путь не подтвердился.',
    'The filename match warrants checking the log. The full path was not confirmed.'],
  accessViolation: ['Зафиксирован код нарушения доступа. Причину сбоя нужно уточнить по журналу.',
    'A memory access violation code was recorded. Review the log for the underlying cause.'],
  runtimeLoaderError: ['Windows вернула код загрузчика. Возможен отсутствующий или несовместимый компонент.',
    'Windows returned a loader error. A component may be missing or incompatible.'],
  gpuTemperature: ['Предупреждение использует температурный порог драйвера этого адаптера.',
    'Warnings use this adapter’s driver-reported temperature threshold.'],
  storageEvents: ['События относятся к системе хранения. По одной записи нельзя определить причину или неисправный диск.',
    'The events come from the storage stack. They do not identify a failed drive or its cause on their own.'],
  managedMods: ['Хеш или наличие управляемых файлов не совпадает с локальной записью установки.',
    'Managed file hashes or presence differ from the local installation record.'],
  graphicsConfig: ['Проверяется структура известного файла настроек игры.',
    'The check reads the structure of a supported game configuration.'],
  dotNet: ['Версия сверяется с игровым манифестом и семейством установленной среды.',
    'The check compares the game manifest with an installed runtime family.'],
  localClock: ['Можно проверить локальную дату и параметры Windows. Сетевой эталон времени не используется.',
    'The check reads the local date and Windows configuration without using a network clock.'],
  legacyDirectX: ['Набор библиотек зависит от игры. Дополнительные компоненты нужны только некоторым играм.',
    'Library requirements vary by game. Only some titles require the legacy components.'],
};

function FindingRow({item, onAction, busy}: {item: Finding; onAction: (action: string) => void; busy: boolean}) {
  const attention = ['problem', 'warning'].includes(item.status);
  const title = ['visualCpp', 'directX', 'dotNet', 'webview'].includes(item.action)
    ? b('Официальная страница', 'Official page') : label(item.action);
  return <article className={'doctor-finding ' + item.status}>
    <div className="doctor-finding-title">
      {attention ? <CircleAlert size={18} aria-hidden="true"/> : <CheckCircle2 size={18} aria-hidden="true"/>}
      <strong>{label(item.key)}</strong><span className="diag-status">{label(item.status)}</span>
    </div>
    <div className="doctor-detail">
      {(item.detail || item.number != null) && <p>{item.detail}{item.detail && item.number != null ? ' · ' : ''}{item.number != null && metric(item.number, item.unit)}</p>}
      <p className="diag-muted">{label(item.source)} · {b('Уверенность', 'Confidence')} {label(item.confidence).toLocaleLowerCase()}</p>
      {causes[item.key] && (attention || item.status === 'partial') && <p>{b(...causes[item.key])}</p>}
      {item.action && manualAdvice.includes(item.action) && <p>{label(item.action)}</p>}
      {item.action && item.risk !== 'none' && <p className="diag-muted">{label(item.risk)} · {label(item.undo)}</p>}
    </div>
    {item.action && !manualAdvice.includes(item.action) &&
      <button className="button" disabled={busy} onClick={() => onAction(item.action)}>{title}</button>}
  </article>;
}

export function Doctor({games, initialGame, onTool, onChanged}: {games: Game[]; initialGame: string;
  onTool: (tool: string, gameId: string) => void; onChanged: () => Promise<void>}) {
  const [game, setGame] = useState(initialGame);
  const [current, setCurrent] = useState<Report>();
  const [selected, setSelected] = useState<Report>();
  const [history, setHistory] = useState<DoctorHistory>();
  const [busy, setBusy] = useState(false), [error, setError] = useState(''), [message, setMessage] = useState('');
  const [plan, setPlan] = useState<FixPlan>();
  const [preview, setPreview] = useState<object>();
  const [clear, setClear] = useState(false);
  const [undo, setUndo] = useState('');
  const [component, setComponent] = useState(false);
  const report = selected ?? current;
  async function loadHistory() { setHistory(await doctorRequest<DoctorHistory>('history')); }
  useEffect(() => {
    if (desktop) {
      void loadHistory().catch(error => setError(diagnosticError(error)));
      void doctorRequest<{webviewInstaller:boolean}>('availableActions')
        .then(value => setComponent(value.webviewInstaller)).catch(() => {});
    }
  }, []);
  useRefresh(async () => {
    try {
      const next = await doctorRequest<Report | null>('status');
      setCurrent(next ?? undefined);
      if (current?.state === 'running' && next?.state !== 'running') await loadHistory();
    } catch (error) { setError(diagnosticError(error)); }
  }, current?.state === 'running' ? 800 : 4500, desktop);

  async function run(action: () => Promise<void>) {
    setBusy(true); setError(''); setMessage('');
    try { await action(); } catch (error) { setError(diagnosticError(error)); }
    finally { setBusy(false); }
  }
  async function start(mode: 'quick' | 'full') {
    setSelected(undefined); setPreview(undefined); setPlan(undefined);
    setCurrent(await doctorRequest<Report>('start', {mode, id: game}));
  }
  async function action(fix: string) {
    const id = report?.gameId || game;
    if (fix === 'openSaves' || fix === 'openMods') {
      onTool(fix === 'openSaves' ? 'saves' : 'mods', id);
      return;
    }
    await run(async () => {
      if (!mutations.includes(fix)) {
        await doctorRequest('open', {fix, id});
        return;
      }
      const path = fix === 'rebind' ? await open({multiple: false, filters: [{name: 'Windows EXE', extensions: ['exe']}]}) : '';
      if (fix === 'rebind' && typeof path !== 'string') return;
      setPlan(await doctorRequest<FixPlan>('fixPrepare', {fix, id, path}));
    });
  }
  async function apply() {
    if (!plan) return;
    await doctorRequest('fixApply', {review: plan.review, confirmed: true});
    if (plan.fix === 'rebind') setUndo('rebindUndo');
    else if (plan.fix === 'restoreGraphics') setUndo('undoGraphics');
    else if (['rebindUndo', 'undoGraphics'].includes(plan.fix)) setUndo('');
    if (['rebind', 'rebindUndo'].includes(plan.fix)) await onChanged();
    setPlan(undefined);
    setMessage(b('Действие выполнено. Можно повторить проверку.', 'Action completed. You can scan again.'));
  }
  async function exportFile() {
    if (!report) return;
    const path = await save({defaultPath: 'PlaySpace-Doctor.json', filters: [{name: 'JSON', extensions: ['json']}]});
    if (path) {
      await doctorRequest('export', {report: report.id, path, confirmed: true});
      setPreview(undefined);
    }
  }

  if (!desktop) return <DiagnosticEmpty>{b('Doctor доступен в настольной версии для Windows.', 'Doctor is available in the Windows desktop app.')}</DiagnosticEmpty>;
  const progress = current?.state === 'running';
  const findings = report?.findings ?? [];
  const count = (status: string) => findings.filter(item => item.status === status).length;
  return <section className="diag-stack" aria-label="PlaySpace Doctor">
    {error && <NoticeText error>{error}</NoticeText>}
    {message && <NoticeText>{message}</NoticeText>}
    <section className="diag-panel">
      <div className="diag-header"><h2><Stethoscope size={19}/> {b('Диагностика Windows и игр', 'Windows and game diagnosis')}</h2>
        <GamePicker games={games} value={game} onChange={setGame}/></div>
      <p>{b('Быстрая проверка собирает сведения Windows и проверяет запуск. Полная добавляет доступные данные SMART, журналы игры и целостность управляемых модов.',
        'Quick scan reads Windows evidence and launch checks. Full scan adds available SMART data, game logs and managed mod integrity.')}</p>
      <div className="diag-actions">
        <button className="button primary" disabled={busy || progress} onClick={() => void run(() => start('quick'))}>{label('quick')}</button>
        <button className="button" disabled={busy || progress} onClick={() => void run(() => start('full'))}>{label('full')}</button>
        {current && progress && <button className="button" onClick={() => void run(async () => {
          await doctorRequest('cancel', {report: current.id});
        })}>{b('Отменить проверку', 'Cancel scan')}</button>}
      </div>
      {progress && <div className="doctor-progress" role="status">
        <span>{label(current.stage)}</span>
        <progress value={current.progress} max={100} aria-label={b('Ход диагностики', 'Diagnostic progress')}/>
        <strong>{current.progress}%</strong>
      </div>}
    </section>
    {plan && <section className="diag-panel" aria-label={b('Предпросмотр исправления', 'Review fix')}>
      <h2>{label(plan.fix)}</h2>
      <p>{label(plan.risk)} · {label(plan.undo)}</p>
      <dl className="diag-values">{Object.entries(plan.change).map(([field, value]) => {
        const labels: Record<string, string> = {before: b('Текущее', 'Current'), after: b('Предлагаемое', 'Proposed'),
          publisher: b('Издатель', 'Publisher'), file: b('Файл или папка', 'File or folder'), count: b('Файлов', 'Files'),
          bytes: b('Байт', 'Bytes'), beforeBytes: b('Текущий размер, байт', 'Current bytes'),
          afterBytes: b('Размер копии, байт', 'Backup bytes')};
        return <div key={field}><dt>{labels[field] ?? field}</dt><dd>{value}</dd></div>;
      })}</dl>
      <div className="diag-actions">
        <button className="button primary" disabled={busy} onClick={() => void run(apply)}>{b('Подтвердить исправление', 'Confirm fix')}</button>
        <button className="button" disabled={busy} onClick={() => setPlan(undefined)}>{b('Отмена', 'Cancel')}</button>
      </div>
    </section>}
    {report && <section className="diag-panel">
      <div className="diag-header"><h2><ClipboardList size={19}/> {b('Результат', 'Results')}</h2>
        <div className="diag-actions">
          <button className="button" disabled={busy || report.state === 'running'} onClick={() => void run(async () =>
            setPreview(await doctorRequest<object>('exportPreview', {report: report.id})))}>
            <ArrowDownToLine size={16}/> {b('Экспорт отчёта', 'Export report')}</button>
          {selected && <button className="button" onClick={() => { setSelected(undefined); setPreview(undefined); }}>{b('Закрыть отчёт', 'Close report')}</button>}
        </div></div>
      <p className="diag-muted">{label(report.mode)} · {report.gameName || 'Windows'} · {timestamp(report.startedAt)} · {label(report.state)}</p>
      <div className="doctor-counts">
        <span>{b('Проблемы', 'Problems')} · <strong>{count('problem')}</strong></span>
        <span>{b('Предупреждения', 'Warnings')} · <strong>{count('warning')}</strong></span>
        <span><strong>{count('checked')}</strong> {b('проверено', 'checked')}</span>
        <span><strong>{findings.length - count('problem') - count('warning') - count('checked')}</strong> {b('частичных проверок', 'partial checks')}</span>
      </div>
      {findings.length > 0 && <div className="doctor-findings">
        {findings.map((item, index) => <FindingRow key={item.key + '-' + index} item={item} onAction={action} busy={busy}/>)}
      </div>}
      {!findings.length && report.state !== 'running' && <DiagnosticEmpty>{b('Проверка не вернула показаний.', 'The scan returned no readings.')}</DiagnosticEmpty>}
    </section>}
    {preview && <ExportPreview preview={preview} onClose={() => setPreview(undefined)} onSave={() => void run(exportFile)} busy={busy}/>}
    <section className="diag-panel"><h2>{b('Обслуживание PlaySpace', 'PlaySpace maintenance')}</h2>
      <div className="diag-actions">
        <button className="button" disabled={busy} onClick={() => void action('clearCache')}>{label('clearCache')}</button>
        <button className="button" disabled={busy} onClick={() => void action('reliability')}>{label('reliability')}</button>
        {component && <button className="button" disabled={busy} onClick={() => void action('webviewInstaller')}>{label('webviewInstaller')}</button>}
        {undo && <button className="button" disabled={busy} onClick={() => void action(undo)}>{label(undo)}</button>}
      </div>
    </section>
    <section className="diag-panel"><div className="diag-header"><h2>{b('История проверок', 'Scan history')}</h2>
      {history?.reports.length ? <button className="button" disabled={busy || progress} onClick={() => setClear(true)}>{b('Очистить историю', 'Clear history')}</button> : null}
    </div>
      {clear && <div className="diag-confirm">
        <p>{b('Подтвердите удаление всех сохранённых отчётов Doctor.', 'Confirm deletion of all saved Doctor reports.')}</p>
        <button className="button" disabled={busy || progress} onClick={() => void run(async () => {
          await doctorRequest('historyClear', {confirmed: true}); setClear(false); setCurrent(undefined);
          setSelected(undefined); setPreview(undefined); await loadHistory();
        })}>{b('Подтвердить удаление', 'Confirm deletion')}</button>
        <button className="button" onClick={() => setClear(false)}>{b('Отмена', 'Cancel')}</button>
      </div>}
      {history?.skipped ? <NoticeText>{b('Пропущено повреждённых отчётов', 'Unreadable reports skipped')} {history.skipped}</NoticeText> : null}
      {!history?.reports.length && <p className="diag-muted">{b('Сохранённых отчётов пока нет.', 'No saved reports yet.')}</p>}
      <ul className="diag-rows">{history?.reports.map(item => <li key={item.id}>
        <div><strong>{item.gameName || 'Windows'}</strong>
          <small>{label(item.mode)} · {timestamp(item.startedAt)} · {label(item.state)}</small></div>
        <button className="button" disabled={busy} onClick={() => void run(async () => {
          setSelected(await doctorRequest<Report>('status', {report: item.id})); setPreview(undefined);
        })}>{b('Открыть отчёт', 'Open report')}</button>
      </li>)}</ul>
    </section>
  </section>;
}
