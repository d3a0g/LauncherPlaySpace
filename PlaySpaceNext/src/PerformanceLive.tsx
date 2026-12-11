import {useEffect, useState} from 'react';
import {Activity, ChevronRight, Monitor} from 'lucide-react';
import {Chart, DiagnosticEmpty, NoticeText, SensorValue, useRefresh} from './DiagnosticsUi';
import {gib, mib, performanceRequest, type Active, type Inventory, type LiveData, type Point, type Settings} from './diagnosticsApi';
import {bilingual as b, diagnosticError, diagnosticLabel as label, metric} from './diagnosticsText';

export function ActiveSessions({active, stop}: {active: Active[]; stop?: (id: string) => void}) {
  if (!active.length) return <p className="diag-muted">{b('Активных записей нет', 'No active recordings')}</p>;
  return <ul className="diag-rows">
    {active.map(item => <li key={item.id}>
      <div><strong>{item.gameName || label(item.kind)}</strong>
        <small>{label(item.state)} · {metric(item.elapsed, b('с', 's'), 0)}
          {item.remaining != null && ' · ' + b('осталось ', 'remaining ') + metric(item.remaining, b('с', 's'), 0)}
        </small></div>
      <div><strong>{metric(item.fps, 'FPS')} · {metric(item.frameMs, 'ms')}</strong><small>{label(item.frames)}</small></div>
      {stop && item.kind === 'benchmark' && <button className="button" onClick={() => stop(item.id)}>{b('Остановить запись', 'Stop recording')}</button>}
    </li>)}
  </ul>;
}

export function PerformanceLive({options, onDoctor}: {options: Settings; onDoctor: () => void}) {
  const [inventory, setInventory] = useState<Inventory>();
  const [data, setData] = useState<LiveData>();
  const [error, setError] = useState('');
  const [range, setRange] = useState(60);
  const [adapter, setAdapter] = useState('');
  const [capture, setCapture] = useState('');
  useEffect(() => {
    let mounted = true;
    void performanceRequest<Inventory>('inventory').then(value => {
      if (mounted) setInventory(value);
    }).catch(error => { if (mounted) setError(diagnosticError(error)); });
    return () => { mounted = false; };
  }, []);

  useEffect(() => {
    function pause() {
      if (document.hidden) void performanceRequest('release').catch(() => {});
    }
    document.addEventListener('visibilitychange', pause);
    return () => {
      document.removeEventListener('visibilitychange', pause);
      void performanceRequest('release').catch(() => {});
    };
  }, []);

  useRefresh(async () => {
    try {
      const current = await performanceRequest<LiveData>('live', {range, capture, visible: true});
      setData(current);
      if (capture && !current.active.some(item => item.id === capture)) setCapture('');
      setError('');
    } catch (error) {
      setError(diagnosticError(error));
    }
  }, options.graphSeconds * 1000);

  const hardware = inventory?.hardware;
  const gpuInfo = hardware?.gpus.find(item => item.key === adapter) ?? hardware?.gpus[0];
  const latest = data?.latest;
  const gpu = latest?.gpus.find(item => item.key === gpuInfo?.key);
  const chart = (read: (point: Point) => number | null | undefined) =>
    (data?.points ?? []).map(point => ({x: point.at, y: read(point)}));
  const gpuAt = (p: Point) => p.gpus.find(item => item.key === gpuInfo?.key);
  const gap = Math.max(options.sensorSeconds * 3000, 11000);
  return <div className="diag-stack">
    {error && <NoticeText error>{error}</NoticeText>}
    {!options.monitoring && <NoticeText>{b('Мониторинг выключен в настройках.', 'Monitoring is disabled in settings.')}</NoticeText>}
    {options.monitoring && !data && !error && <NoticeText>{b('Получаем показания Windows…', 'Reading Windows counters…')}</NoticeText>}
    <section className="diag-panel" aria-label={b('Показания оборудования', 'Hardware readings')}>
      <div className="diag-header"><h2><Activity size={19}/> {b('Показания сейчас', 'Live readings')}</h2>
        {(hardware?.gpus.length ?? 0) > 1 && <label className="diag-inline">{b('Адаптер', 'Adapter')}
          <select value={gpuInfo?.key} onChange={event => setAdapter(event.target.value)}>{hardware?.gpus.map(g =>
            <option key={g.key} value={g.key}>{g.name}</option>)}</select></label>}
      </div>
      <div className="diag-stats">
        <SensorValue label="CPU" value={metric(latest?.cpu, '%')} note={hardware?.cpu || undefined}/>
        <SensorValue label="GPU" value={metric(gpu?.busy, '%')} note={gpuInfo?.name}/>
        <SensorValue label="RAM" value={metric(gib(latest?.ramBytes), 'GiB')} note={hardware?.ramBytes ? b('Всего ', 'Total ') + metric(gib(hardware.ramBytes), 'GiB') : undefined}/>
        <SensorValue label={b('Выделенная VRAM', 'Dedicated VRAM')} value={metric(gib(gpu?.dedicatedBytes), 'GiB')}
          note={gpuInfo ? b('Всего ', 'Total ') + metric(gib(gpuInfo.dedicatedBytes), 'GiB') : undefined}/>
      </div>
      <dl className="diag-values">
        {options.temperatures && <>
          <div><dt>{b('Температура CPU', 'CPU temperature')}</dt><dd>{metric(latest?.cpuTemp, '°C')}</dd></div>
          <div><dt>{b('Температура GPU', 'GPU temperature')}</dt><dd>{metric(gpu?.temp, '°C')}</dd></div>
          <div><dt>GPU Hot Spot</dt><dd>{metric(gpu?.hotspot, '°C')}</dd></div>
          <div><dt>{b('Порог GPU от драйвера', 'GPU driver warning threshold')}</dt><dd>{metric(gpu?.warningTemp, '°C')}</dd></div>
        </>}
        <div><dt>{b('Частота CPU', 'CPU clock')}</dt><dd>{metric(latest?.cpuMhz, b('МГц', 'MHz'), 0)}</dd></div>
        <div><dt>{b('Частота узла GPU', 'GPU node clock')}</dt><dd>{metric(gpu?.mhz, b('МГц', 'MHz'), 0)}</dd></div>
        <div><dt>{b('Частота памяти GPU', 'GPU memory clock')}</dt><dd>{metric(gpu?.memoryMhz, b('МГц', 'MHz'), 0)}</dd></div>
        <div><dt>{b('Вентилятор GPU', 'GPU fan')}</dt><dd>{metric(gpu?.fanRpm, b('об/мин', 'RPM'), 0)}</dd></div>
        <div><dt>{b('Питание GPU от целевого', 'GPU power relative to target')}</dt><dd>{metric(gpu?.powerPercent, '%')}</dd></div>
        <div><dt>{b('Мощность GPU', 'GPU power')}</dt><dd>{metric(gpu?.watts, b('Вт', 'W'))}</dd></div>
        <div><dt>{b('Мощность CPU', 'CPU power')}</dt><dd>{metric(latest?.cpuWatts, b('Вт', 'W'))}</dd></div>
        <div><dt>{b('Время работы Windows', 'Windows uptime')}</dt><dd>{metric(latest?.uptime != null ? latest.uptime / 3600 : null, b('ч', 'h'))}</dd></div>
      </dl>
      {latest && (latest.cpuTemp == null || gpu?.temp == null) && options.temperatures &&
        <p className="diag-muted">{b('Часть датчиков недоступна на данном оборудовании.', 'Some sensors are unavailable on this hardware.')}</p>}
      {latest?.cores.length ? <details className="diag-details"><summary>{b('Нагрузка по логическим процессорам', 'Logical processor utilization')}</summary>
        <div className="diag-core-list">{latest.cores.map((core, index) => <span key={index}>{index + 1} · {metric(core, '%', 0)}</span>)}</div>
      </details> : null}
    </section>
    <section className="diag-panel">
      <div className="diag-header"><h2>{b('Графики', 'Charts')}</h2>
        <div className="diag-actions">
          <label className="diag-inline">{b('Интервал', 'Window')}
            <select value={capture || range} onChange={event => {
              const value = event.target.value;
              if (['60', '300', '900'].includes(value)) { setCapture(''); setRange(Number(value)); }
              else setCapture(value);
            }}>
              {[60, 300, 900].map(seconds => <option key={seconds} value={seconds}>{seconds / 60} {b('мин', 'min')}</option>)}
              {data?.active.map(item => <option key={item.id} value={item.id}>{b('Сессия', 'Session')} · {item.gameName}</option>)}
            </select>
          </label>
        </div>
      </div>
      <div className="diag-charts">
        <Chart title="CPU" points={chart(p => p.cpu)} unit="%" fixedMax={100} gap={gap}/>
        <Chart title="GPU" points={chart(p => gpuAt(p)?.busy)} unit="%" fixedMax={100} gap={gap}/>
        <Chart title="RAM" points={chart(p => gib(p.ramBytes))} unit="GiB" fixedMax={gib(hardware?.ramBytes) || undefined} gap={gap}/>
        <Chart title="VRAM" points={chart(p => gib(gpuAt(p)?.vramBytes))} unit="GiB" fixedMax={gib(gpuInfo?.dedicatedBytes) || undefined} gap={gap}/>
        {options.temperatures && <>
          <Chart title={b('Температура GPU', 'GPU temperature')} points={chart(p => gpuAt(p)?.temp)} unit="°C" gap={gap}/>
          <Chart title={b('Температура CPU', 'CPU temperature')} points={chart(p => p.cpuTemp)} unit="°C" gap={gap}/>
        </>}
        {options.disks && <>
          <Chart title={b('Активность дисков', 'Disk activity')} points={chart(p => p.disk)} unit="%" fixedMax={100} gap={gap}/>
          <Chart title={b('Чтение с дисков', 'Disk reads')} points={chart(p => mib(p.readBps))} unit="MiB/s" gap={gap}/>
          <Chart title={b('Запись на диски', 'Disk writes')} points={chart(p => mib(p.writeBps))} unit="MiB/s" gap={gap}/>
        </>}
        <Chart title={b('Приём по сети', 'Network receive')} points={chart(p => mib(p.rxBps))} unit="MiB/s" gap={gap}/>
        <Chart title={b('Передача по сети', 'Network send')} points={chart(p => mib(p.txBps))} unit="MiB/s" gap={gap}/>
      </div>
    </section>
    <section className="diag-panel"><h2>{b('Активные записи', 'Active recordings')}</h2><ActiveSessions active={data?.active ?? []}/></section>
    <section className="diag-panel">
      <div className="diag-header"><h2><Monitor size={19}/> {b('Оборудование', 'Hardware')}</h2>
        <button className="button" onClick={onDoctor}>Doctor <ChevronRight size={15}/></button>
      </div>
      {hardware ? <>
        <dl className="diag-values">
          <div><dt>Windows</dt><dd>{hardware.windows || '—'}</dd></div>
          <div><dt>{b('Материнская плата', 'Motherboard')}</dt><dd>{hardware.board || '—'}</dd></div>
          <div><dt>{b('Физические ядра / логические потоки', 'Physical cores / logical threads')}</dt>
            <dd>{metric(hardware.physicalCores, '', 0)} / {metric(hardware.logicalCores || null, '', 0)}</dd></div>
          <div><dt>{b('Среда Direct3D в Windows', 'Windows Direct3D runtime')}</dt><dd>{hardware.directxMajor ?? '—'}</dd></div>
        </dl>
        <ul className="diag-rows">
          {hardware.gpus.map(item => <li key={item.key}><strong>{item.name}</strong>
            <small>{b('Драйвер ', 'Driver ')}{item.driver || '—'} · {b('Уровень функций ', 'Feature level ')}{item.featureLevel || '—'}
              {' · '}{b('Общая память ', 'Shared memory ')}{metric(gib(item.sharedBytes), 'GiB')}</small></li>)}
          {hardware.displays.map((display, index) => <li key={index}><strong>{display.name || b('Дисплей', 'Display')}</strong>
            <small>{display.width} × {display.height}{' · '}{metric(display.hertz, b('Гц', 'Hz'), 0)}</small></li>)}
          {inventory?.volumes.map(vol => <li key={vol.drive}><strong>{vol.drive} {vol.kind === 'unknown' ? '' : label(vol.kind)}</strong>
            <small>{vol.filesystem} · {metric(gib(vol.freeBytes), 'GiB')} / {metric(gib(vol.totalBytes), 'GiB')}</small></li>)}
        </ul>
      </> : <DiagnosticEmpty>{label('unavailable')}</DiagnosticEmpty>}
    </section>
  </div>;
}
