import {useCallback,useEffect,useRef,useState} from 'react';
import {History, Layers3, RefreshCw, Trash2, X} from 'lucide-react';
import {desktop,request} from './api';
import {actionTracker} from './analytics';
import {t,useLanguage,type Language} from './i18n';
import {themeNames,type CalendarRule,type Theme} from './atmosphere';
import type {DesignArt} from './AtmosphereScene';

type Localized=Record<Language,string>;
interface ThemeUpdate {
  id:Theme;version:number;background?:string;banner?:string;decoration?:string;
  accent?:string;light?:number;density?:number;variant?:'compact'|'wide';
  headline?:Localized;description?:Localized;
}
interface DesignStatus {
  available:boolean;offline:boolean;designSystem:string;
  revision:number|null;cachedRevision:number|null;previousRevision:number|null;
  manifest:{calendar:CalendarRule[];themes:ThemeUpdate[];changelog:Localized}|null;
}
type ResultStatus='installed'|'current'|'offline'|'noKey'|'builtIn';
type Preferences=Record<string,unknown>;
type DesignAction='sync'|'rollback'|'clear';
const initial:DesignStatus={available:false,offline:false,designSystem:'1.0',revision:null,cachedRevision:null,previousRevision:null,manifest:null};
const messages:Record<ResultStatus,string>={
  installed:'Оформление обновлено.',current:'Оформление актуально.',offline:'Проверка оформления недоступна офлайн.',
  noKey:'Открытый ключ канала оформления ещё не настроен.',builtIn:'Используются встроенные темы.',
};

export function useDesignChannel(prefs:Preferences,ready:boolean,visible:boolean,onPrefs:(value:Preferences)=>void){
  const [status,setStatus]=useState(initial);
  const [working,setWorking]=useState<DesignAction|null>(null);
  const [message,setMessage]=useState('');
  const [error,setError]=useState(false);
  const operation=useRef(false);
  const builtIn=prefs.LiveDesignBuiltIn===true;
  const auto=prefs.LiveDesignAuto!==false;
  const news=prefs.LiveDesignNews!==false;
  const offline=prefs.OfflineMode===true;
  const reload=useCallback(async ()=>{
    if(!desktop)return;
    const updated=await request<DesignStatus>('live_design',{action:'get'});
    setStatus(updated);
  },[]);
  useEffect(()=>{
    if(ready)void reload().catch(()=>{});
  },[ready,builtIn,offline,reload]);
  const act=useCallback(async (action:DesignAction,automatic=false)=>{
    if(!desktop||operation.current)return;
    operation.current=true;
    if(!automatic){setWorking(action);setError(false);setMessage('');}
    try{
      const report=actionTracker();
      const result=await request<{state?:ResultStatus}>('live_design',{action,automatic});
      if(result.state==='installed')report('live_design_applied');
      if(!automatic||result.state==='installed')await reload();
      if(!automatic||news&&result.state==='installed'){
        setError(false);
        setMessage(result.state?messages[result.state]:action==='rollback'?'Предыдущая ревизия восстановлена.':'Кеш оформления очищен.');
      }
    }catch(error){
      if(!automatic){
        const reason=String(error);
        const cancelled=reason.includes('Cancelled');
        setError(!cancelled);setMessage(cancelled?'Загрузка отменена.':t('Не удалось обновить оформление.')+' '+t(reason));
      }
    }finally{if(!automatic)setWorking(null);operation.current=false;}
  },[news,reload]);
  useEffect(()=>{
    if(!ready||!desktop||!visible||!auto||!status.available||builtIn||offline)return;
    const first=setTimeout(()=>void act('sync',true),12000);
    const interval=setInterval(()=>void act('sync',true),6*3600*1000);
    return ()=>{clearTimeout(first);clearInterval(interval);};
  },[ready,visible,auto,status.available,builtIn,offline,act]);
  async function setPreference(id:'LiveDesignAuto'|'LiveDesignBuiltIn'|'LiveDesignNews',value:boolean){
    if(!desktop)return;
    try{
      const result=await request<Preferences>('workspace',{area:'settings',action:'save',value:{[id]:value}});
      onPrefs(result);setMessage('Готово');setError(false);await reload();
    }catch{setMessage('Не удалось сохранить оформление.');setError(true);}
  }
  const cancel=()=>{void request('live_design',{action:'cancel'}).catch(()=>{});};
  return {status,working,message,error,offline,builtIn,auto,news,reload,act,setPreference,cancel};
}
export type DesignChannel=ReturnType<typeof useDesignChannel>;

export function useThemeArt(channel:DesignChannel,theme:Theme,backgrounds:boolean,decorations:boolean):DesignArt|undefined{
  const language=useLanguage();
  const version=channel.builtIn?null:channel.status.revision;
  const entry=channel.status.manifest?.themes.find(item=>item.id===theme);
  const [loaded,setLoaded]=useState<{revision:number;id:Theme;background?:string;banner?:string;decoration?:string}>();
  const background=backgrounds?entry?.background:undefined;
  const banner=backgrounds?entry?.banner:undefined;
  const decoration=decorations?entry?.decoration:undefined;
  const {reload}=channel;
  useEffect(()=>{
    if(!version||!background&&!banner&&!decoration)return;
    let active=true;
    const file=(name?:string)=>name?request<string|null>('live_design',{action:'asset',revision:version,file:name}):Promise.resolve(null);
    void Promise.all([file(background),file(banner),file(decoration)]).then(([bg,hero,ornament])=>{
      if(active)setLoaded({revision:version,id:theme,background:bg??undefined,banner:hero??undefined,decoration:ornament??undefined});
    }).catch(()=>{if(active)void reload().catch(()=>{});});
    return ()=>{active=false;};
  },[version,theme,background,banner,decoration,reload]);
  if(!version||!entry)return undefined;
  const images=loaded?.revision===version&&loaded.id===theme?loaded:undefined;
  return {accent:entry.accent,light:entry.light,density:entry.density,variant:entry.variant,
    headline:entry.headline?.[language],description:entry.description?.[language],
    background:background?images?.background:undefined,banner:banner?images?.banner:undefined,decoration:decoration?images?.decoration:undefined};
}

export function LiveDesignSettings({channel,theme,version}:{channel:DesignChannel;theme:Theme;version:string}){
  const language=useLanguage();
  const {status,working,message,error,offline,builtIn,auto,news,act,setPreference,cancel}=channel;
  const disabled=!desktop||!!working;
  return <section className="settings-stack" aria-label="PlaySpace Live Design">
    <section className="settings-sheet">
      <header className="settings-sheet-heading"><Layers3 size={21}/><div><h2>PlaySpace Live Design</h2>
        <p>{t(status.available?'Визуальные обновления':'Встроенное оформление')}</p></div></header>
      <label className="settings-row"><span><strong>{t('Автоматически обновлять оформление')}</strong>
        <small>{t('Проверять наличие новых визуальных пакетов.')}</small></span>
        <input type="checkbox" className="switch" checked={auto} disabled={disabled||builtIn}
          onChange={event=>void setPreference('LiveDesignAuto',event.target.checked)}/></label>
      <label className="settings-row"><span><strong>{t('Использовать только встроенные темы')}</strong>
        <small>{t('Хранить текущий кеш для последующего включения.')}</small></span>
        <input type="checkbox" className="switch" checked={builtIn} disabled={disabled}
          onChange={event=>void setPreference('LiveDesignBuiltIn',event.target.checked)}/></label>
      <label className="settings-row"><span><strong>{t('Сообщать об обновлении оформления')}</strong>
        <small>{t('Показывать сообщение после автоматической установки.')}</small></span>
        <input type="checkbox" className="switch" checked={news} disabled={disabled}
          onChange={event=>void setPreference('LiveDesignNews',event.target.checked)}/></label>
      <div className="native-actions">
        <button className="button primary" disabled={disabled||builtIn} onClick={()=>void act('sync')}><RefreshCw size={16}/>{t('Проверить обновления')}</button>
        <button className="button" disabled={disabled||!status.previousRevision} onClick={()=>void act('rollback')}><History size={16}/>{t('Восстановить предыдущую ревизию')}</button>
        <button className="button" disabled={disabled||!status.cachedRevision&&!status.previousRevision} onClick={()=>void act('clear')}><Trash2 size={16}/>{t('Очистить кеш оформления')}</button>
        {working==='sync'&&<button className="button" onClick={cancel}><X size={16}/>{t('Отмена')}</button>}
      </div>
      {(working||message||offline)&&<p className={`notice ${error?'error':''}`} role={error?'alert':'status'}>
        {t(working?'Проверка оформления…':message||'Проверка оформления недоступна офлайн.')}</p>}
    </section>
    <section className="settings-sheet" aria-labelledby="about-design">
      <header className="settings-sheet-heading"><h2 id="about-design">{t('О программе')}</h2></header>
      <div className="settings-row"><strong>PlaySpace</strong><span>{version}</span></div>
      <div className="settings-row"><strong>{t('Версия дизайн-системы')}</strong><span>{status.designSystem}</span></div>
      <div className="settings-row"><strong>{t('Ревизия Live Design')}</strong><span>{status.revision??t('Встроенное оформление')}</span></div>
      <div className="settings-row"><strong>{t('Активная тема')}</strong><span>{t(themeNames[theme])}</span></div>
      {status.manifest&&<div className="settings-row"><strong>{t('История изменений')}</strong><span>{status.manifest.changelog[language]}</span></div>}
    </section>
  </section>;
}
