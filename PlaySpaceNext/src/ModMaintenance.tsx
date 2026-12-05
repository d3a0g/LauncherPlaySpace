import {useState} from 'react';
import {t} from './i18n';

type Package = {Id:string; Name?:string; Version:string};
type Dependency = {package:string; dependency:string; found:string|null};
type Audit = {
  checked:number;
  issues:{path:string; kind:string; owners:string[]}[];
  repairable:string[];
  dependencies:Dependency[];
};
type Plan = {
  mode:'repair'|'update';
  package:string;
  review:string;
  version?:string;
  files?:{path:string; modified:boolean}[];
  packages?:{id:string; from:string|null; to:string; dependencies?:string[]}[];
  dependencies?:Dependency[];
  loader?:boolean;
};
const fileIssues:Record<string,string> = {
  missing:'Файл отсутствует',
  modified:'Файл изменён вне PlaySpace',
  blocked:'Файл недоступен для проверки',
};

function Dependencies({entries}:{entries:Dependency[]}) {
  return entries.length>0&&<>
    <h4>{t('Недостающие зависимости')}</h4>
    <ul>{entries.map(({package:owner,dependency,found},index)=><li key={index}>
      <strong>{owner}</strong> · {dependency}{found&&' · '+t('В сборке')+' '+found}
    </li>)}</ul>
  </>;
}

export function ModMaintenance({gameId,installed,loader,busy,execute}:{
  gameId:string; installed:Package[]; loader:string; busy:boolean;
  execute:(operation:string,payload:Record<string,unknown>,message?:string,reload?:boolean)=>Promise<any>;
}) {
  const [audit,setAudit]=useState<Audit>();
  const [plan,setPlan]=useState<Plan>();
  const [allowLoader,setAllowLoader]=useState(false);
  const [backup,setBackup]=useState<string>();
  const args={id:gameId,kind:'thunderstore'};

  async function check() {
    const result=await execute('mods',{...args,action:'maintenance_verify'},'');
    if(result)setAudit(result);
  }
  async function review(mode:Plan['mode'],id:string) {
    setPlan(undefined);
    setBackup(undefined);
    setAllowLoader(false);
    const result=await execute('mods',{...args,action:'maintenance_plan',mode,package:id},'');
    if(result)setPlan({...result,mode,package:id});
  }
  async function apply(approved:Plan) {
    const result=await execute('mods',{
      ...args,action:'maintenance_apply',mode:approved.mode,package:approved.package,
      review:approved.review,confirmed:true,allowLoader,
    },approved.mode==='repair'?'Мод восстановлен':'Моды обновлены',true);
    if(result){
      setPlan(undefined);
      setBackup(result.backup??undefined);
      if(audit)await check();
    }
  }
  async function remove(id:string) {
    const result=await execute('mods',{...args,action:'uninstall',package:id},'Готово',true);
    if(result){setAudit(undefined);setPlan(undefined);}
  }

  const loaderRequired=!!plan&&(plan.loader||(plan.mode==='repair'&&plan.package===loader));
  const hasChanges=!!plan&&((plan.files?.length??0)>0||(plan.packages?.length??0)>0);
  return <section className="native-section">
    <h3>{t('Установленные моды')}</h3>
    <div className="native-actions">
      <button className="button" disabled={busy} onClick={()=>void check()}>{t('Проверить сборку')}</button>
    </div>
    {audit&&<div className="native-section" aria-label={t('Проверка сборки')}>
      <p>{t('Проверено файлов')} {audit.checked}</p>
      {audit.issues.length>0?<ul>{audit.issues.map(issue=><li key={issue.path}>
        {t(fileIssues[issue.kind]??issue.kind)} · <code className="file-path">{issue.path}</code>
        {issue.owners.length>0&&' · '+issue.owners.join(', ')}
      </li>)}</ul>:<p>{t('Файлы сборки в порядке')}</p>}
      <Dependencies entries={audit.dependencies}/>
    </div>}
    {installed.map(pkg=><div className="native-row" key={pkg.Id}>
      <div><strong>{pkg.Name||pkg.Id}</strong><p>{pkg.Version}</p></div>
      <div>
        {audit?.repairable.includes(pkg.Id)&&<button className="button" disabled={busy}
          aria-label={t('Восстановить мод')+' '+pkg.Id}
          onClick={()=>void review('repair',pkg.Id)}>{t('Восстановить мод')}</button>}
        {pkg.Version!=='local'&&<button className="button" disabled={busy}
          aria-label={t('Найти обновление мода')+' '+pkg.Id}
          onClick={()=>void review('update',pkg.Id)}>{t('Найти обновление мода')}</button>}
        <button className="button" disabled={busy} onClick={()=>void remove(pkg.Id)}>{t('Удалить')}</button>
      </div>
    </div>)}
    {backup&&<p role="status">{t('Копия изменённых файлов')} · <code className="file-path">{backup}</code></p>}
    {plan&&<div className="native-section">
      <h3>{t(plan.mode==='repair'?'План восстановления мода':'План обновления мода')} · {plan.package}</h3>
      {!hasChanges&&<p>{t(plan.mode==='repair'?'Файлы мода в порядке':'Версия мода актуальна')}</p>}
      {!!plan.files?.length&&<>
        <p>{t('Исходная версия')} {plan.version}</p>
        <ul>{plan.files.map(file=><li key={file.path}>
          <code className="file-path">{file.path}</code>{file.modified&&' · '+t('Будет сохранена копия')}
        </li>)}</ul>
      </>}
      {!!plan.packages?.length&&<ul>{plan.packages.map(pkg=><li key={pkg.id}>
        <strong>{pkg.id}</strong> · {pkg.from?pkg.from+' → ':t('Добавить')+' '}{pkg.to}
        {!!pkg.dependencies?.length&&' · '+pkg.dependencies.join(', ')}
      </li>)}</ul>}
      <Dependencies entries={plan.dependencies??[]}/>
      {loaderRequired&&<label className="native-toggle">
        <input type="checkbox" checked={allowLoader} disabled={busy} onChange={event=>setAllowLoader(event.target.checked)}/>
        {t('Разрешить исполняемые файлы загрузчика')}
      </label>}
      <div className="native-actions">
        {hasChanges&&<button className="button primary"
          disabled={busy||!!plan.dependencies?.length||(loaderRequired&&!allowLoader)}
          onClick={()=>void apply(plan)}>{t(plan.mode==='repair'?'Подтвердить восстановление':'Подтвердить обновление')}</button>}
        <button className="button" disabled={busy} onClick={()=>setPlan(undefined)}>{t('Закрыть')}</button>
      </div>
    </div>}
  </section>;
}
