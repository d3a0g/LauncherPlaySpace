import {useState} from 'react';
import {bilingual as b} from './diagnosticsText';

type Plan = {review: string; changes: {setting: string; before: string | null; after: string | null}[]; file: string};
type Props = {gameId: string; busy: boolean; form: Record<string, unknown>;
  execute: <T = any>(operation: string, payload?: Record<string, any>, message?: string, reload?: boolean) => Promise<T>;
  available: boolean};
const presets = [
  ['performance', 'Максимальная производительность', 'Maximum performance', 'Низкое качество, масштаб 75%, снятие лимита FPS.', 'Low detail, 75% render scale, no frame cap.'],
  ['balanced', 'Сбалансированный', 'Balanced', 'Среднее качество, масштаб 85%, лимит 60 FPS.', 'Medium detail, 85% render scale, 60 FPS cap.'],
  ['quality', 'Максимальное качество', 'Maximum quality', 'Высокое качество, масштаб 100%, лимит 60 FPS.', 'High detail, 100% render scale, 60 FPS cap.'],
  ['stable30', 'Цель 30 FPS', '30 FPS target', 'Лимит 30 FPS и масштаб 90%.', '30 FPS cap with 90% render scale.'],
  ['stable60', 'Цель 60 FPS', '60 FPS target', 'Лимит 60 FPS и масштаб 85%.', '60 FPS cap with 85% render scale.'],
  ['highRefresh', 'Высокая частота кадров', 'High frame rate', 'Низкое качество и лимит 120 FPS.', 'Low detail and a 120 FPS cap.'],
  ['powerSaver', 'Энергосбережение', 'Power saving', 'Низкое качество, масштаб 75%, лимит 45 FPS.', 'Low detail, 75% render scale, 45 FPS cap.'],
  ['custom', 'Пользовательский', 'Custom', 'Используются значения из формы графики.', 'Uses the current values in the graphics form.'],
] as const;

export function GraphicsPresets({gameId, busy, form, execute, available}: Props) {
  const [preset, setPreset] = useState<string>('balanced');
  const [plan, setPlan] = useState<Plan>();
  const [applied, setApplied] = useState(false);
  const presetInfo = presets.find(item => item[0] === preset) ?? presets[1];
  if (!available) return null;
  const payload = {id: gameId, preset, value: preset === 'custom' ? form : undefined};
  return <section className="native-section diag-stack">
    <h3>{b('Профили Unreal', 'Unreal profiles')}</h3>
    <div className="diag-actions">
      <label className="diag-field">{b('Пресет', 'Preset')}<select value={preset} onChange={event => {
        setPreset(event.target.value); setPlan(undefined);
      }}>{presets.map(item => <option key={item[0]} value={item[0]}>{b(item[1], item[2])}</option>)}</select></label>
      <button className="button" disabled={busy} onClick={async () => {
        const result = await execute<Plan>('graphics', {action: 'preset_plan', ...payload});
        setPlan(result || undefined);
      }}>{b('Предпросмотр', 'Preview changes')}</button>
    </div>
    <p>{b(presetInfo[3], presetInfo[4])} {b('Фактический FPS измеряется в бенчмарке.', 'Measure actual FPS in a benchmark.')}</p>
    {plan && <div className="diag-stack" aria-label={b('Изменения профиля', 'Preset changes')}>
      <p>{plan.file} · {b('Перед записью сохраняется резервная копия.', 'PlaySpace saves a backup before writing.')}</p>
      <div className="diag-table-scroll"><table className="diag-table">
        <thead><tr><th>{b('Параметр', 'Setting')}</th><th>{b('Сейчас', 'Current')}</th><th>{b('Предлагается', 'Proposed')}</th></tr></thead>
        <tbody>{plan.changes.map(change => <tr key={change.setting}><th scope="row">{change.setting}</th>
          <td>{change.before ?? '—'}</td><td>{change.after ?? '—'}</td></tr>)}</tbody>
      </table></div>
      <div className="diag-actions">
        <button className="button primary" disabled={busy || !plan.changes.length} onClick={async () => {
          const result = await execute('graphics', {action: 'preset_apply', ...payload, review: plan.review, confirmed: true});
          if (result) { setPlan(undefined); setApplied(true); }
        }}>{b('Применить профиль', 'Apply preset')}</button>
        <button className="button" disabled={busy} onClick={() => setPlan(undefined)}>{b('Отмена', 'Cancel')}</button>
      </div>
    </div>}
    {applied && <button className="button" disabled={busy} onClick={async () => {
      const prepared = await execute<{review: string}>('graphics', {action: 'preset_undo_plan', id: gameId});
      if (!prepared || !window.confirm(b('Вернуть настройки, сохранённые перед применением пресета?', 'Restore the configuration saved before applying the preset?'))) return;
      const result = await execute('graphics', {action: 'preset_undo', id: gameId, review: prepared.review, confirmed: true});
      if (result) setApplied(false);
    }}>{b('Отменить применение', 'Undo preset')}</button>}
  </section>;
}
