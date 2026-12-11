import {useEffect, useRef} from 'react';
import {Activity, Ban} from 'lucide-react';
import {bilingual as b, diagnosticLabel as label, metric} from './diagnosticsText';

export function NoticeText({children, error = false}: {children: React.ReactNode; error?: boolean}) {
  return <div className={error ? 'notice error' : 'notice'} role={error ? 'alert' : 'status'}>{children}</div>;
}

export function DiagnosticEmpty({children}: {children: React.ReactNode}) {
  return <div className="diag-empty"><Ban size={19} aria-hidden="true"/><p>{children}</p></div>;
}

export function SensorValue({label, value, note}: {label: string; value: string; note?: string}) {
  return <div className="diag-stat"><span>{label}</span><strong>{value}</strong>
    <small>{note ?? (value === '—' ? b('Датчик или показание недоступно', 'Sensor or reading unavailable') : '')}</small>
  </div>;
}

export type PlotPoint = {x: number; y: number | null | undefined};
export function Chart({title, points, unit, fixedMax, gap = Infinity}: {
  title: string; points: PlotPoint[]; unit: string; fixedMax?: number; gap?: number;
}) {
  const values = points.filter(p => p.y != null && Number.isFinite(p.y));
  const min = points[0]?.x ?? 0;
  const span = Math.max(1, (points.at(-1)?.x ?? min) - min);
  const ceiling = Math.max(1, fixedMax ?? Math.max(...values.map(p => p.y ?? 0)) * 1.12);
  const coordinate = (p: PlotPoint) => [(p.x - min) * 400 / span, 74 - Math.max(0, p.y ?? 0) * 66 / ceiling];
  const lines: number[][][] = [];
  let series: number[][] = [], last = -Infinity;
  for (const point of points) {
    if (point.y == null || !Number.isFinite(point.y) || point.x - last > gap) {
      if (series.length) lines.push(series);
      series = [];
    }
    if (point.y != null && Number.isFinite(point.y)) series.push(coordinate(point));
    last = point.x;
  }
  if (series.length) lines.push(series);
  const current = metric(values.at(-1)?.y, unit);
  return <figure className="diag-chart">
    <figcaption><span>{title}</span><strong>{current}</strong></figcaption>
    {values.length ? <svg viewBox="0 0 400 80" preserveAspectRatio="none" role="img"
      aria-label={title + ', ' + b('последнее значение ', 'last reading ') + current}>
      {[8, 41, 74].map(y => <line key={y} x1={0} x2={400} y1={y} y2={y} className="chart-grid"/>)}
      {lines.map((line, index) => line.length < 2
        ? <circle key={index} cx={line[0][0]} cy={line[0][1]} r={3} className="chart-dot"/>
        : <polyline key={index} vectorEffect="non-scaling-stroke" className="chart-line"
            points={line.map(point => point.join(',')).join(' ')}/>)}
    </svg> : <div className="chart-placeholder"><Activity size={20} aria-hidden="true"/>{label('unavailable')}</div>}
    <div className="chart-scale"><span>0</span><span>{values.length ? metric(ceiling, unit) : ''}</span></div>
  </figure>;
}

export function useRefresh(callback: () => void | Promise<void>, interval: number, active = true) {
  const saved = useRef(callback);
  const running = useRef(false);
  useEffect(() => { saved.current = callback; }, [callback]);
  useEffect(() => {
    if (!active) return;
    async function update() {
      if (document.hidden || running.current) return;
      running.current = true;
      try { await saved.current(); } finally { running.current = false; }
    }
    void update();
    const timer = window.setInterval(update, interval);
    document.addEventListener('visibilitychange', update);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', update);
    };
  }, [interval, active]);
}

export function ExportPreview({preview, onSave, onClose, busy, csv = false}: {
  preview: object; onSave: (format: 'json' | 'csv') => void; onClose: () => void; busy: boolean; csv?: boolean;
}) {
  return <section className="diag-panel" aria-label={b('Предпросмотр экспорта', 'Export preview')}>
    <h3>{b('Предпросмотр экспорта', 'Export preview')}</h3>
    <p>{b('Из отчёта исключены пути, аргументы запуска, имена игр и идентификаторы библиотеки.',
      'The report excludes paths, launch arguments, game names and library identifiers.')}</p>
    <pre className="diag-json" tabIndex={0}>{JSON.stringify(preview, null, 2)}</pre>
    <div className="diag-actions">
      <button className="button primary" disabled={busy} onClick={() => onSave('json')}>{b('Сохранить JSON', 'Save JSON')}</button>
      {csv && <button className="button" disabled={busy} onClick={() => onSave('csv')}>{b('Сохранить сводку CSV', 'Save CSV summary')}</button>}
      <button className="button" disabled={busy} onClick={onClose}>{b('Закрыть', 'Close')}</button>
    </div>
  </section>;
}
