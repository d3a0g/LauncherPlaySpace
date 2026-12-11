import {useEffect,useState} from 'react';
import {Check, Eye, Snowflake} from 'lucide-react';
import {t} from './i18n';
import {defaultNewYear,holidays,themeNames,themes,validMonthDay,type AtmospherePreferences,type Density,type Quality,type Theme} from './atmosphere';

const qualityNames:Record<Quality,string>={auto:'Автоматически',off:'Выключено',minimal:'Минимальное',balanced:'Сбалансированное',high:'Высокое'};
const particleNames:Record<Density,string>={off:'Выключено',low:'Низкая',medium:'Средняя',high:'Высокая'};
const toggleItems=[
  {id:'backgrounds',label:'Сезонные фоны',description:'Показывать фон выбранного сезона.'},
  {id:'decorations',label:'Декоративные элементы',description:'Ветки, узоры, украшения и частицы.'},
  {id:'garlands',label:'Гирлянды',description:'Праздничные огни в новогодней теме.'},
  {id:'motion',label:'Анимации интерфейса',description:'Движение в интерфейсе и сезонном оформлении.'},
  {id:'banner',label:'Сезонный баннер',description:'Показывать баннер над библиотекой.'},
  {id:'greetings',label:'Праздничные приветствия',description:'Поздравление с 30 декабря по 5 января.'},
  {id:'countdown',label:'Обратный отсчёт',description:'Показывать время до Нового года в декабре.'},
  {id:'pauseInGame',label:'Приостанавливать эффекты в игре',description:'Декор становится статичным при активном игровом процессе.'}
] as const;

export function AtmosphereSettings({options,theme,preview,onPreview,onSave}:{
  options:AtmospherePreferences;theme:Theme;preview?:Theme;onPreview:(theme?:Theme)=>void;
  onSave:(options:AtmospherePreferences)=>Promise<void>;
}){
  const [form,setForm]=useState(options);
  const [status,setStatus]=useState<'saving'|'saved'|'error'|'idle'>('idle');
  useEffect(()=>{setForm(options);},[options]);
  function change<K extends keyof AtmospherePreferences>(key:K,value:AtmospherePreferences[K]){
    setForm(prev=>({...prev,[key]:value}));setStatus('idle');
  }
  const invalid=!!form.newYear&&(!validMonthDay(form.newYear.start)||!validMonthDay(form.newYear.end));
  async function save(){
    if(invalid)return;
    setStatus('saving');
    try{await onSave(form);setStatus('saved');}
    catch{setStatus('error');}
  }
  return <section className="settings-stack" aria-label={t('Сезонное оформление')}>
    <section className="settings-sheet">
      <header className="settings-sheet-heading">
        <Snowflake size={20}/><div><h2>PlaySpace Atmosphere</h2><p>{t('Активная тема')} · {t(themeNames[theme])}</p></div>
      </header>
      <div className="settings-row">
        <label htmlFor="atmosphere-theme"><strong>{t('Оформление')}</strong><small>{t('Выберите тему или настройте автоматическую смену.')}</small></label>
        <select id="atmosphere-theme" value={form.theme} onChange={event=>change('theme',event.target.value as AtmospherePreferences['theme'])}>
          {(['auto',...themes] as const).map(item=><option key={item} value={item}>{t(themeNames[item])}</option>)}
        </select>
      </div>
      <div className="settings-row">
        <span><strong>{t('Предпросмотр темы')}</strong><small>{t('Проверьте оформление перед сохранением.')}</small></span>
        <div className="settings-preview-controls"><select aria-label={t('Предпросмотр темы')} value={preview??''}
          onChange={event=>onPreview(event.target.value as Theme||undefined)}>
          <option value="">{t('Текущее оформление')}</option>
          {themes.map(item=><option key={item} value={item}>{t(themeNames[item])}</option>)}
        </select><button className="button" disabled={form.theme==='auto'} aria-label={t('Показать выбранную тему')}
          onClick={()=>onPreview(form.theme==='auto'?undefined:form.theme)}><Eye size={16}/></button></div>
      </div>
      <div className="settings-row"><label htmlFor="atmosphere-quality"><strong>{t('Качество эффектов')}</strong>
        <small>{t('Автоматический режим учитывает ресурсы и плавность интерфейса.')}</small></label>
        <select id="atmosphere-quality" value={form.quality} onChange={event=>change('quality',event.target.value as Quality)}>
          {Object.entries(qualityNames).map(([id,label])=><option key={id} value={id}>{t(label)}</option>)}
        </select>
      </div>
      <div className="settings-row"><label htmlFor="atmosphere-particles"><strong>{t('Интенсивность частиц')}</strong></label>
        <select id="atmosphere-particles" value={form.particles} onChange={event=>change('particles',event.target.value as Density)}>
          {Object.entries(particleNames).map(([id,label])=><option key={id} value={id}>{t(label)}</option>)}
        </select>
      </div>
      <div className="settings-row"><label htmlFor="atmosphere-light"><strong>{t('Интенсивность освещения')}</strong></label>
        <div className="settings-range"><input id="atmosphere-light" type="range" min="0" max="100" step="5" value={form.light}
          onChange={event=>change('light',Number(event.target.value))}/><output>{form.light}%</output></div>
      </div>
      {toggleItems.map(item=><label key={item.id} className="settings-row">
        <span><strong>{t(item.label)}</strong><small>{t(item.description)}</small></span>
        <input type="checkbox" className="switch" checked={form[item.id]} onChange={event=>change(item.id,event.target.checked)}/>
      </label>)}
    </section>
    <section className="settings-sheet">
      <header className="settings-sheet-heading"><div><h2>{t('Календарь оформления')}</h2></div></header>
      <div className="settings-row"><label htmlFor="season-region"><strong>{t('Праздничный календарь')}</strong></label>
        <select id="season-region" value={form.region} onChange={event=>change('region',event.target.value as AtmospherePreferences['region'])}>
          <option value="orthodox">{t('Православный')}</option><option value="western">{t('Западный')}</option>
        </select>
      </div>
      <div className="settings-row"><label htmlFor="season-hemisphere"><strong>{t('Календарь сезонов')}</strong></label>
        <select id="season-hemisphere" value={form.hemisphere} onChange={event=>change('hemisphere',event.target.value as AtmospherePreferences['hemisphere'])}>
          <option value="north">{t('Северное полушарие')}</option><option value="south">{t('Южное полушарие')}</option>
        </select>
      </div>
      <label className="settings-row"><span><strong>{t('Свой новогодний период')}</strong><small>{t('Дата в формате ММ-ДД.')}</small></span>
        <input type="checkbox" className="switch" checked={!!form.newYear} onChange={event=>change('newYear',event.target.checked?defaultNewYear:null)}/>
      </label>
      {form.newYear&&<div className="settings-row settings-date-range"><label>{t('Начало периода')}<input maxLength={5} value={form.newYear.start}
        aria-invalid={!validMonthDay(form.newYear.start)} onChange={event=>change('newYear',{...form.newYear!,start:event.target.value})}/></label>
        <label>{t('Конец периода')}<input maxLength={5} value={form.newYear.end} aria-invalid={!validMonthDay(form.newYear.end)}
          onChange={event=>change('newYear',{...form.newYear!,end:event.target.value})}/></label></div>}
      <fieldset className="holiday-settings"><legend>{t('Автоматическое оформление праздников')}</legend>
        {holidays.map(item=><label key={item}><input type="checkbox" checked={!form.disabledHolidays.includes(item)} onChange={event=>
          change('disabledHolidays',event.target.checked?form.disabledHolidays.filter(theme=>theme!==item):[...form.disabledHolidays,item])}/>
          {t(themeNames[item])}</label>)}
      </fieldset>
    </section>
    <footer className="settings-actions">
      <button className="button primary" disabled={status==='saving'||invalid} onClick={()=>void save()}><Check size={16}/>{t('Сохранить')}</button>
      {status==='saved'&&<span role="status">{t('Готово')}</span>}
      {status==='error'&&<span role="alert">{t('Не удалось сохранить оформление.')}</span>}
    </footer>
  </section>;
}
