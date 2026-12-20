import {useEffect, useState} from 'react';
import {actionTracker} from './analytics';
import {save} from '@tauri-apps/plugin-dialog';
import {ArrowDownToLine, GitCompare, History, Trash2} from 'lucide-react';
import {Chart, DiagnosticEmpty, ExportPreview, NoticeText, SensorValue} from './DiagnosticsUi';
import {gib, performanceRequest, primaryGpu, type Comparison, type Delta, type Rule,
  type Session, type SessionList} from './diagnosticsApi';
import {bilingual as b, diagnosticError, diagnosticLabel as label, metric, timestamp} from './diagnosticsText';
import type {Game} from './types';
import {t} from './i18n';

type GameFilter = {games: Game[]; value: string; onChange: (id: string) => void; all?: boolean};
export function GamePicker({games, value, onChange, all = true}: GameFilter) {
  return <label className="diag-field">{b('Игра', 'Game')}
    <select aria-label={b('Игра', 'Game')} value={value} onChange={event => onChange(event.target.value)}>
      <option value="">{all ? b('Все игры', 'All games') : b('Выберите игру', 'Select a game')}</option>
      {games.map(game => <option key={game.id} value={game.id}>{game.name}</option>)}
    </select>
  </label>;
}

export function RuleList({rules}: {rules: Rule[]}) {
  if (!rules.length) return <p className="diag-muted">{b('Соберите несколько измерений для рекомендаций.', 'Collect more measurements to get recommendations.')}</p>;
  return <ul className="diag-rows">
    {rules.map(rule => <li key={rule.key}><div>
      <strong>{label(rule.key)}</strong>
      <small>{label(rule.action)}</small></div>
      <div><strong>{metric(rule.observed, rule.unit)} {rule.reference != null && ' / ' + metric(rule.reference, rule.unit)}</strong>
        <small>{b('Уверенность', 'Confidence')} · {label(rule.confidence)}</small></div>
    </li>)}
  </ul>;
}

const graphicsLabels: Record<string, readonly [string, string]> = {
  TargetFps: ['Целевой FPS', 'Target FPS'], RenderScale: ['Масштаб рендера', 'Render scale'],
  ResolutionWidth: ['Ширина', 'Width'], ResolutionHeight: ['Высота', 'Height'],
  Quality: ['Качество', 'Quality'], WindowMode: ['Режим окна', 'Window mode'],
  ApplyOnLaunch: ['Применять при запуске', 'Apply at launch'], UnlimitedFps: ['Без лимита FPS', 'Uncapped FPS'],
};
function graphicsValue(value: unknown) {
  return typeof value === 'boolean' ? value ? b('Да', 'Yes') : b('Нет', 'No') : value == null ? '—' : t(String(value));
}

function GraphicsTable({a, other}: {a: Session; other?: Session}) {
  const keys = [...new Set([...Object.keys(a.graphics), ...Object.keys(other?.graphics ?? {})])];
  if (!keys.length) return <p className="diag-muted">{b('Параметры профиля не сохранены.', 'No profile settings were saved.')}</p>;
  return <div className="diag-table-scroll"><table className="diag-table">
    <thead><tr><th>{b('Настройка', 'Setting')}</th><th>{other ? 'A' : b('Записано', 'Recorded')}</th>{other && <th>B</th>}</tr></thead>
    <tbody>{keys.map(key => <tr key={key}><th scope="row">{graphicsLabels[key] ? b(...graphicsLabels[key]) : key}</th>
      <td>{graphicsValue(a.graphics[key])}</td>{other && <td>{graphicsValue(other.graphics[key])}</td>}</tr>)}</tbody>
  </table></div>;
}

function FrameDetails({session}: {session: Session}) {
  const frame = session.frame;
  const gpu = primaryGpu(session);
  return <>
    <p className="diag-muted">{label(session.status)} · {timestamp(session.startedAt)} · {label(session.frameState)} · {metric(session.seconds, b('с', 's'), 0)}</p>
    <div className="diag-stats">
      <SensorValue label={b('Средний FPS', 'Average FPS')} value={metric(frame?.averageFps, 'FPS')}/>
      <SensorValue label="1% Low" value={metric(frame?.low1, 'FPS')}/>
      <SensorValue label="0.1% Low" value={metric(frame?.low01, 'FPS')}/>
      <SensorValue label={b('Средняя температура GPU', 'Average GPU temperature')} value={metric(gpu?.temp.average, '°C')}/>
    </div>
    <dl className="diag-values">
      <div><dt>{b('Профиль запуска', 'Launch profile')}</dt><dd>{session.launchProfile || b('Обычный запуск', 'Standard launch')}</dd></div>
      <div><dt>{b('Сцена бенчмарка', 'Benchmark scene')}</dt><dd>{session.scene || '—'}</dd></div>
      <div><dt>{b('Медианный FPS', 'Median FPS')}</dt><dd>{metric(frame?.medianFps, 'FPS')}</dd></div>
      <div><dt>{b('Мин. / макс. FPS по одному интервалу', 'Min / max FPS per interval')}</dt><dd>{metric(frame?.minFps)} / {metric(frame?.maxFps)}</dd></div>
      <div><dt>{b('Среднее время кадра', 'Mean frame time')}</dt><dd>{metric(frame?.meanMs, 'ms')}</dd></div>
      <div><dt>{b('Время кадра P95 / P99', 'Frame time P95 / P99')}</dt><dd>{metric(frame?.p95Ms, 'ms')} / {metric(frame?.p99Ms, 'ms')}</dd></div>
      <div><dt>{b('Интервалы / скачки', 'Intervals / spikes')}</dt><dd>{metric(frame?.count, '', 0)} / {metric(frame?.spikes, '', 0)}</dd></div>
      <div><dt>{b('Суммарное время интервалов', 'Total interval time')}</dt><dd>{metric(frame?.measuredSeconds, b('с', 's'))}</dd></div>
      <div><dt>{b('Показания оборудования', 'Hardware samples')}</dt><dd>{metric(session.totals.samples, '', 0)}</dd></div>
      <div><dt>{b('CPU / наиболее занятый поток', 'CPU / busiest thread')}</dt><dd>{metric(session.totals.cpu.average, '%')} / {metric(session.totals.busiestCore.average, '%')}</dd></div>
      <div><dt>{b('Температура CPU, средняя / макс.', 'CPU temperature, mean / max')}</dt><dd>{metric(session.totals.cpuTemp.average, '°C')} / {metric(session.totals.cpuTemp.max, '°C')}</dd></div>
      <div><dt>{b('Температура GPU, средняя / макс.', 'GPU temperature, mean / max')}</dt><dd>{metric(gpu?.temp.average, '°C')} / {metric(gpu?.temp.max, '°C')}</dd></div>
      <div><dt>{b('RAM / VRAM в среднем', 'Mean RAM / VRAM')}</dt><dd>{metric(gib(session.totals.ram.average), 'GiB')} / {metric(gib(gpu?.dedicated.average), 'GiB')}</dd></div>
      <div><dt>{b('Подтверждённые сгенерированные кадры', 'Identified generated frames')}</dt>
        <dd>{frame?.generatedFrames ? metric(frame.generatedFrames, '', 0) : b('Нет подтверждённых данных', 'No confirmed data')}</dd></div>
    </dl>
    {frame?.points.length ? <div className="diag-charts">
      <Chart title={b('Среднее время кадра', 'Mean frame time')} unit="ms" points={frame.points.map(p => ({x: p.second, y: p.meanMs}))}/>
      <Chart title={b('Пиковое время кадра', 'Peak frame time')} unit="ms" points={frame.points.map(p => ({x: p.second, y: p.maxMs}))}/>
    </div> : null}
    <details className="diag-details"><summary>{b('Оборудование и настройки записи', 'Recorded hardware and settings')}</summary>
      <p>{session.hardware.cpu || '—'} · {metric(gib(session.hardware.ramBytes), 'GiB')} · {session.hardware.windows || '—'}</p>
      {session.hardware.gpus.map(item => <p key={item.key}>{item.name} · {metric(gib(item.dedicatedBytes), 'GiB')} · {item.driver || '—'}</p>)}
      <GraphicsTable a={session}/>
      <p className="diag-muted">{b('Методика', 'Method')} · {session.method}</p>
    </details>
  </>;
}

function ComparisonPanel({value}: {value: Comparison}) {
  const rows: {label: string; value: Delta; unit: string; bytes?: boolean}[] = [
    {label: b('Средний FPS', 'Average FPS'), value: value.fps, unit: 'FPS'},
    {label: '1% Low', value: value.low1, unit: 'FPS'},
    {label: 'P99', value: value.p99, unit: 'ms'},
    {label: 'RAM', value: value.ram, unit: 'GiB', bytes: true},
    {label: 'VRAM', value: value.vram, unit: 'GiB', bytes: true},
    {label: b('Температура GPU', 'GPU temperature'), value: value.gpuTemp, unit: '°C'},
  ];
  return <section className="diag-panel">
    <h2>{b('Сравнение сессий', 'Session comparison')}</h2>
    <div className="diag-pair">{[value.a, value.b].map((session, index) => <div key={session.id}>
      <strong>{index === 0 ? 'A' : 'B'} · {session.gameName || label(session.kind)}</strong>
      <small>{timestamp(session.startedAt)} · {session.launchProfile || b('Обычный запуск', 'Standard launch')}</small>
      <small>{session.hardware.cpu || '—'} · {session.hardware.gpus.map(item => item.name + ' ' + (item.driver || '—')).join(', ') || '—'}</small>
    </div>)}</div>
    <div className="diag-table-scroll"><table className="diag-table">
      <thead><tr><th>{b('Метрика', 'Metric')}</th><th>A</th><th>B</th><th>{b('Разница B − A', 'Change B − A')}</th></tr></thead>
      <tbody>{rows.map(row => {
        const d = row.value;
        const toValue = (n: number | null | undefined) => metric(row.bytes ? gib(n) : n, row.unit);
        return <tr key={row.label}><th scope="row">{row.label}</th><td>{toValue(d?.a)}</td><td>{toValue(d?.b)}</td>
          <td>{d && d.difference > 0 ? '+' : ''}{toValue(d?.difference)}{d?.percent != null && ' · ' + (d.percent > 0 ? '+' : '') + metric(d.percent, '%')}</td></tr>;
      })}</tbody>
    </table></div>
    <GraphicsTable a={value.a} other={value.b}/>
    {value.warnings.length > 0 && <ul className="diag-warning-list">{value.warnings.map(key => <li key={key}>{label(key)}</li>)}</ul>}
  </section>;
}

export function PerformanceHistory({games, initialGame, onGraphics}: {games: Game[]; initialGame: string;
  onGraphics: (id: string) => void}) {
  const [game, setGame] = useState(initialGame), [from, setFrom] = useState(''), [to, setTo] = useState('');
  const [sort, setSort] = useState('recent'), [offset, setOffset] = useState(0), [refresh, setRefresh] = useState(0);
  const [list, setList] = useState<SessionList>();
  const [a, setA] = useState(''), [other, setOther] = useState('');
  const [comparison, setComparison] = useState<Comparison>();
  const [selected, setSelected] = useState<Session>();
  const [preview, setPreview] = useState<object>();
  const [rules, setRules] = useState<Rule[]>([]);
  const [busy, setBusy] = useState(false), [error, setError] = useState('');
  const [remove, setRemove] = useState('');
  useEffect(() => {
    let mounted = true;
    setList(undefined);
    const date = (input: string, late: boolean) => input ? new Date(input + (late ? 'T23:59:59.999' : 'T00:00:00')).getTime() : undefined;
    void performanceRequest<SessionList>('sessions', {id: game, sort, offset, from: date(from, false), to: date(to, true)})
      .then(value => { if (mounted) setList(value); })
      .catch(error => { if (mounted) setError(diagnosticError(error)); });
    return () => { mounted = false; };
  }, [game, from, to, sort, offset, refresh]);

  async function run(action: () => Promise<void>) {
    setBusy(true); setError('');
    try { await action(); } catch (error) { setError(diagnosticError(error)); }
    finally { setBusy(false); }
  }
  async function select(session: Session) {
    setPreview(undefined); setRules([]);
    setSelected(await performanceRequest<Session>('session', {session: session.id}));
    if (games.some(game => game.id === session.gameId)) {
      setRules(await performanceRequest<Rule[]>('recommend', {id: session.gameId, session: session.id}));
    }
  }
  async function exportFile(format: 'csv' | 'json') {
    if (!selected) return;
    const path = await save({defaultPath: 'PlaySpace-session.' + format, filters: [{name: format.toUpperCase(), extensions: [format]}]});
    if (path) {
      await performanceRequest('sessionExport', {session: selected.id, path, format, confirmed: true});
      setPreview(undefined);
    }
  }
  const slots = [{value: a, change: setA, title: 'A'}, {value: other, change: setOther, title: 'B'}];
  return <div className="diag-stack">
    {error && <NoticeText error>{error}</NoticeText>}
    <section className="diag-panel">
      <div className="diag-header"><h2><History size={19}/> {b('История измерений', 'Measurement history')}</h2>
        <button className="button" onClick={() => setRefresh(refresh + 1)}>{b('Обновить', 'Refresh')}</button></div>
      <div className="diag-form">
        <GamePicker games={games} value={game} onChange={value => { setGame(value); setOffset(0); }}/>
        <label className="diag-field">{b('С даты', 'From')}<input type="date" value={from} onChange={e => { setFrom(e.target.value); setOffset(0); }}/></label>
        <label className="diag-field">{b('По дату', 'To')}<input type="date" value={to} onChange={e => { setTo(e.target.value); setOffset(0); }}/></label>
        <label className="diag-field">{b('Сортировка', 'Sort')}
          <select value={sort} onChange={e => { setSort(e.target.value); setOffset(0); }}>
            <option value="recent">{b('Сначала новые', 'Newest first')}</option>
            <option value="duration">{b('По длительности', 'By duration')}</option>
            <option value="fps">{b('По среднему FPS', 'By average FPS')}</option>
          </select></label>
      </div>
      {list?.skipped ? <NoticeText>{b('Пропущено повреждённых записей', 'Unreadable records skipped')} {list.skipped}</NoticeText> : null}
      {!list && !error && <p className="diag-muted" role="status">{b('Загрузка истории…', 'Loading history…')}</p>}
      {list && !list.sessions.length && <DiagnosticEmpty>{b('За выбранный период записей нет.', 'No recordings in the selected period.')}</DiagnosticEmpty>}
      <ul className="diag-rows">
        {list?.sessions.map(session => <li key={session.id}><div>
          <strong>{session.gameName || label(session.kind)}</strong>
          <small>{timestamp(session.startedAt)} · {label(session.kind)} · {label(session.status)}</small></div>
          <strong>{metric(session.frame?.averageFps, 'FPS')}</strong>
          <button className="button" disabled={busy} onClick={() => void run(() => select(session))}>{b('Открыть', 'Open')}</button></li>)}
      </ul>
      {list && list.total > 100 && <div className="diag-actions">
        <button className="button" disabled={offset === 0} onClick={() => setOffset(offset - 100)}>{b('Предыдущая страница', 'Previous page')}</button>
        <button className="button" disabled={offset + 100 >= list.total} onClick={() => setOffset(offset + 100)}>{b('Следующая страница', 'Next page')}</button>
      </div>}
      {list && list.sessions.length > 1 && <div className="diag-compare-controls">
        {slots.map(slot => <label key={slot.title} className="diag-field">{b('Сессия ', 'Session ')}{slot.title}
          <select value={slot.value} onChange={e => slot.change(e.target.value)}>
            <option value="">{b('Выберите запись', 'Select a recording')}</option>
            {list.sessions.map(session => <option key={session.id} value={session.id}>{session.gameName || label(session.kind)} · {timestamp(session.startedAt)}</option>)}
          </select></label>)}
        <button className="button" disabled={busy || !a || !other || a === other} onClick={() => void run(async () => {
          const report = actionTracker();
          setComparison(await performanceRequest<Comparison>('compare', {a, b: other}));
          report('performance_comparison_opened');
        })}>
          <GitCompare size={16}/> {b('Сравнить', 'Compare')}</button>
      </div>}
    </section>
    {comparison && <ComparisonPanel value={comparison}/>}
    {selected && <section className="diag-panel" aria-label={b('Результат сессии', 'Session result')}>
      <div className="diag-header"><h2>{selected.gameName || label(selected.kind)}</h2>
        <button className="button" onClick={() => { setSelected(undefined); setPreview(undefined); }}>{b('Закрыть', 'Close')}</button></div>
      <FrameDetails session={selected}/>
      <div className="diag-actions">
        <button className="button" disabled={busy} onClick={() => void run(async () =>
          setPreview(await performanceRequest<object>('sessionExportPreview', {session: selected.id})))}>
          <ArrowDownToLine size={16}/> {b('Экспорт', 'Export')}</button>
        <button className="button" disabled={busy} onClick={() => setRemove(selected.id)}><Trash2 size={16}/> {b('Удалить запись', 'Delete recording')}</button>
        {games.some(g => g.id === selected.gameId) && <button className="button" onClick={() => onGraphics(selected.gameId)}>{b('Графический профиль', 'Graphics profile')}</button>}
      </div>
      {remove === selected.id && <div className="diag-confirm">
        <p>{b('Подтвердите удаление этой локальной записи.', 'Confirm deletion of this local recording.')}</p>
        <button className="button" disabled={busy} onClick={() => void run(async () => {
          await performanceRequest('sessionRemove', {session: remove, confirmed: true});
          setRemove(''); setSelected(undefined); setPreview(undefined); setRefresh(refresh + 1);
        })}>{b('Подтвердить удаление', 'Confirm deletion')}</button>
        <button className="button" onClick={() => setRemove('')}>{b('Отмена', 'Cancel')}</button>
      </div>}
      <h3>{b('Рекомендации по измерениям', 'Measurement recommendations')}</h3>
      <RuleList rules={rules}/>
    </section>}
    {preview && <ExportPreview preview={preview} onSave={format => void run(() => exportFile(format))}
      onClose={() => setPreview(undefined)} busy={busy} csv/>}
  </div>;
}
