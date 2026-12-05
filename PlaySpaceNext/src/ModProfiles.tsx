import {useEffect,useState} from 'react';
import {save} from '@tauri-apps/plugin-dialog';
import {request} from './api';
import {currentLanguage,t} from './i18n';

type Profile = {id:string; name:string; packages:number; shareable:number};
type Checkpoint = {id:string; kind:string; date?:string|null; working:boolean; changes:Plan['packages']};
type Overview = {profiles:Profile[]; previous:boolean; history:Checkpoint[]};
type SwitchAction = 'profile_switch' | 'profile_rollback';
type Plan = {
  packages:{id:string; from:string|null; to:string|null}[];
  dependencies:{package:string; dependency:string; found:string|null}[];
  conflicts?:{kind:string; path:string; other?:string; owners:string[]|null}[];
  changes?:{path:string; action:'remove'|'write'}[];
  review?:string;
};
type Review = {title:string; plan:Plan; action?:SwitchAction; profile?:string};
type Execute = (operation:string,payload?:Record<string,unknown>,message?:string,reload?:boolean)=>Promise<any>;

const conflictLabels:Record<string,string> = {
  modified:'Файл изменён вне PlaySpace',
  unmanaged:'Файл уже существует и принадлежит игре или стороннему моду',
  missingCurrent:'Файл текущей сборки отсутствует',
  missingOriginal:'Нет исходного файла нужной версии',
  damagedSnapshot:'Файл в сохранённой сборке отсутствует или повреждён',
  pathConflict:'Конфликт путей',
};

export function ThunderstoreProfiles({gameId,installedRevision,busy,execute}:{
  gameId:string;installedRevision?:string;busy:boolean;execute:Execute;
}) {
  const [overview,setOverview]=useState<Overview>();
  const [readError,setReadError]=useState('');
  const [revision,setRevision]=useState(0);
  const [name,setName]=useState('');
  const [baseline,setBaseline]=useState('');
  const [review,setReview]=useState<Review>();
  const [exportError,setExportError]=useState('');
  const args={id:gameId,kind:'thunderstore'};

  useEffect(()=>{
    let active=true;
    request<Overview>('mods',{id:gameId,kind:'thunderstore',action:'profile_overview'})
      .then(result=>{if(active){setOverview(result);setReadError('');}})
      .catch(error=>{if(active)setReadError(String(error));});
    return ()=>{active=false;};
  },[gameId,revision,installedRevision]);

  async function saveProfile(){
    const result=await execute('mods',{...args,action:'profile_save',name});
    if(result){setName('');setRevision(value=>value+1);}
  }

  async function exportProfile(profile:Profile){
    setExportError('');
    const name=profile.name.replace(/[^\p{L}\p{N} _-]+/gu,'_').trim();
    try {
      const path=await save({
        defaultPath:'PlaySpace-'+name+'.json',
        filters:[{name:'JSON',extensions:['json']}],
      });
      if(path)await execute('mods',{...args,action:'build_export',profile:profile.id,path},'Сборка экспортирована');
    } catch (error) {
      setExportError(String(error));
    }
  }

  async function preview(profile?:Pick<Profile,'id'|'name'>,rollback=false,useCurrent=false){
    setReview(undefined);
    const base=overview?.profiles.find(item=>item.id===baseline);
    const compareSaved=!!profile&&!!base&&!useCurrent;
    const action=rollback?'profile_rollback':compareSaved?'profile_compare':'profile_switch';
    const plan:Plan|undefined=await execute('mods',{...args,action,profile:profile?.id,baseline},'');
    if(plan){
      const target=rollback?t('Предыдущая сборка'):profile?.name;
      setReview({
        title:`${compareSaved?base.name:t('Текущая сборка')} → ${target}`,
        plan,
        action:action==='profile_compare'?undefined:action,
        profile:profile?.id,
      });
    }
  }

  async function applyReview(current:Review){
    const result=await execute('mods',{
      ...args,action:current.action,profile:current.profile,review:current.plan.review,confirmed:true,
    },current.action==='profile_rollback'?'Предыдущая сборка восстановлена':'Сборка применена',true);
    setReview(undefined);
    if(result)setRevision(value=>value+1);
  }

  async function mark(checkpoint:Checkpoint){
    const result=await execute('mods',{
      ...args,action:'profile_history_mark',profile:checkpoint.id,working:!checkpoint.working,
    });
    if(result)setRevision(value=>value+1);
  }

  const plan=review?.plan;
  const conflicts=plan?.conflicts??[];
  const changes=plan?.changes??[];
  const blocked=!!plan&&(plan.dependencies.length>0||conflicts.length>0);
  const reviewedProfile=overview?.profiles.find(item=>item.id===review?.profile);
  return <section className="native-section">
    <h3>{t('Сборки модов')}</h3>
    <div className="native-actions">
      <input aria-label={t('Название сборки')} placeholder={t('Название сборки')} value={name}
        maxLength={72} onChange={event=>setName(event.target.value)} />
      <button className="button" disabled={busy||!name.trim()||Array.from(name.trim()).length>36}
        onClick={()=>void saveProfile()}>{t('Сохранить текущую сборку')}</button>
      {overview?.previous&&<button className="button" disabled={busy}
        onClick={()=>void preview(undefined,true)}>{t('Вернуть предыдущую сборку')}</button>}
    </div>
    {readError&&<p role="alert">{t(readError)}</p>}
    {exportError&&<p role="alert">{t(exportError)}</p>}
    {!!overview?.profiles.length&&<>
      {overview.profiles.length>1&&<label className="native-field">{t('Сравнить с')}
        <select value={baseline} disabled={busy} onChange={event=>{setBaseline(event.target.value);setReview(undefined);}}>
          <option value="">{t('Текущая сборка')}</option>
          {overview.profiles.map(profile=><option key={profile.id} value={profile.id}>{profile.name}</option>)}
        </select>
      </label>}
      {overview.profiles.map(profile=><div className="native-row" key={profile.id}>
        <div><strong>{profile.name}</strong>
          <p>{t('Пакетов')} {profile.packages}
            {profile.shareable!==profile.packages&&<> · {t('Пакетов в JSON')} {profile.shareable}</>}
          </p>
        </div>
        <div>
          <button className="button" disabled={busy||profile.id===baseline}
            aria-label={`${t('Сравнить сборку')} ${profile.name}`}
            onClick={()=>void preview(profile)}>{t('Сравнить')}</button>
          <button className="button" disabled={busy||profile.shareable===0}
            aria-label={t('Экспортировать сборку')+' '+profile.name}
            title={profile.shareable===0?t('Для экспорта нужен пакет Thunderstore'):undefined}
            onClick={()=>void exportProfile(profile)}>{t('Экспорт JSON')}</button>
        </div>
      </div>)}
    </>}
    {!!overview?.history.length&&<details className="native-section">
      <summary>{t('История сборок')}</summary>
      {overview.history.map(point=>{
        const label=t(point.kind==='update'?'Перед обновлением модов':'Перед переключением сборки');
        const date=point.date?new Date(point.date).toLocaleString(currentLanguage()):'';
        return <div key={point.id} className="native-row">
          <div>
            <strong>{label}{point.working&&' · '+t('Рабочая сборка')}</strong>
            {date&&<p><time dateTime={point.date??undefined}>{date}</time></p>}
            {!!point.changes.length&&<p>{point.changes.map(change=>
              change.id+' '+(change.from??'—')+' → '+(change.to??'—'),
            ).join(' · ')}</p>}
          </div>
          <div>
            <button className="button" disabled={busy} onClick={()=>void mark(point)}>
              {t(point.working?'Снять отметку рабочей':'Отметить рабочей')}
            </button>
            <button className="button" disabled={busy} onClick={()=>void preview({
              id:point.id,name:date?label+' · '+date:label,
            },false,true)}>{t('Проверить для применения')}</button>
          </div>
        </div>;
      })}
    </details>}
    {review&&plan&&<div className="native-section" aria-label={t('Просмотр плана')}>
      <h3>{review.title}</h3>
      {plan.packages.length>0?<ul>
        {plan.packages.map(({id,from,to})=><li key={id}><strong>{id}</strong> · {from&&to
          ? `${t('Версия')} ${from} → ${to}`
          : from ? `${t('Отключить')} ${from}` : `${t('Добавить')} ${to}`}</li>)}
      </ul>:<p>{t('Список пакетов и их версии совпадают')}</p>}
      {plan.dependencies.length>0&&<>
        <h4>{t('Недостающие зависимости')}</h4>
        <ul>{plan.dependencies.map(({package:owner,dependency,found},index)=><li key={index}>
          <strong>{owner}</strong> · {dependency}{found&&` · ${t('В сборке')} ${found}`}
        </li>)}</ul>
      </>}
      {conflicts.length>0&&<>
        <h4>{t('Проблемы с файлами')}</h4>
        <ul>{conflicts.map(({kind,path,other,owners},index)=><li key={index}>
          {t(conflictLabels[kind]??kind)} · <code className="file-path">{path}</code>
          {other&&<> / <code className="file-path">{other}</code></>}
          {!!owners?.length&&` · ${owners.join(', ')}`}
        </li>)}</ul>
      </>}
      {changes.length>0&&<details><summary>{t('Изменения файлов')} ({changes.length})</summary>
        <ul>{changes.map(change=><li key={change.path}>
          {t(change.action==='remove'?'Удалить':'Записать')} · <code className="file-path">{change.path}</code>
        </li>)}</ul>
      </details>}
      <div className="native-actions">
        {review.action?<button className="button primary" disabled={busy||blocked}
          onClick={()=>void applyReview(review)}>{t(review.action==='profile_rollback'?'Восстановить сборку':'Применить сборку')}</button>
        :reviewedProfile&&<button className="button" disabled={busy||blocked}
          onClick={()=>void preview(reviewedProfile,false,true)}>{t('Проверить для применения')}</button>}
        <button className="button" disabled={busy} onClick={()=>setReview(undefined)}>{t('Закрыть')}</button>
      </div>
    </div>}
  </section>;
}

export function ModProfiles({gameId,kind,execute}:{gameId:string|null;kind:string;execute:(operation:string,payload?:Record<string,any>,message?:string,reload?:boolean)=>Promise<any>}){
 const [profiles,setProfiles]=useState<any[]>([]),[name,setName]=useState(''),[plan,setPlan]=useState<any>(null);
 async function refresh(){const result=await request<any>('mods',{id:gameId,kind,action:'profile_list'});setProfiles(Array.isArray(result)?result:Object.keys(result).map(name=>({id:name,name,packages:result[name].length})));}
 useEffect(()=>{void refresh().catch(()=>{});},[gameId,kind]);
 return <section className="native-section"><h3>{t('Профиль модов')}</h3><div className="native-actions"><input aria-label={t('Название')} placeholder={t('Название')} value={name} onChange={e=>setName(e.target.value)}/><button className="button" onClick={()=>void execute('mods',{id:gameId,kind,action:'profile_save',name}).then(result=>result&&refresh())}>{t('Сохранить')}</button></div>{profiles.map(p=><div className="native-row" key={p.id}><div><strong>{p.name}</strong><p>{p.packages} {t('Моды')}</p></div><button className="button" onClick={()=>void execute('mods',{id:gameId,kind,action:kind==='paradox'?'profile_apply':'profile_activate',profile:p.id,name:p.name,confirmed:kind==='paradox'}).then(result=>result&&(kind==='paradox'?refresh():setPlan({id:p.id,...result})))}>{t('Применить')}</button></div>)}{plan&&<div><h3>{t('Просмотр плана')}</h3>{plan.changes.map((c:any,i:number)=><p key={i}><code>{c.path}</code> · {t(c.action)}</p>)}<button className="button" onClick={()=>void execute('mods',{id:gameId,kind,action:'profile_activate',profile:plan.id,confirmed:true},'Готово',true).then(()=>{setPlan(null);void refresh();})}>{t('Подтвердить')}</button></div>}</section>;
}
