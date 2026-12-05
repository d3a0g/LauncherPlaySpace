import {useEffect,useState} from 'react';
import {Compass,Play} from 'lucide-react';
import {recommendations} from './api';
import {t} from './i18n';
import type {Game,Recommendation} from './types';

type Preference = 'any'|'coop'|'stale'|'unplayed';

export function eligiblePicks(
  games:Game[], catalogue:Recommendation[], preference:Preference, now=Date.now(),
):Game[] {
  const coop=new Set(catalogue.filter(item=>item.categories.some(category=>
    /^(кооп|co[ -]?op|online co[ -]?op|local co[ -]?op)$/i.test(category.trim()),
  )).map(item=>item.id));
  return games.filter(game=>{
    if(game.hidden||!game.exePath)return false;
    if(preference==='coop')return coop.has(game.steamAppId);
    if(preference==='unplayed')return !game.lastLaunchUtc&&game.playedSeconds===0;
    if(preference==='stale')return !!game.lastLaunchUtc&&now-Date.parse(game.lastLaunchUtc)>=30*86_400_000;
    return true;
  });
}

export function EveningPicks({games,busy,allowCatalogue,onLaunch}:{
  games:Game[];busy:boolean;allowCatalogue:boolean;onLaunch:(game:Game)=>void;
}) {
  const [preference,setPreference]=useState<Preference>('any');
  const [catalogue,setCatalogue]=useState<Recommendation[]>();
  const [catalogueError,setCatalogueError]=useState(false);
  const [offset,setOffset]=useState(0);
  useEffect(()=>{
    if(preference!=='coop'||catalogue||!allowCatalogue)return;
    let active=true;
    setCatalogueError(false);
    void recommendations().then(items=>{if(active)setCatalogue(items);})
      .catch(()=>{if(active)setCatalogueError(true);});
    return ()=>{active=false;};
  },[preference,catalogue,allowCatalogue]);
  const activePreference=!allowCatalogue&&preference==='coop'?'any':preference;
  const eligible=eligiblePicks(games,catalogue??[],activePreference)
    .sort((a,b)=>(a.lastLaunchUtc??'').localeCompare(b.lastLaunchUtc??'')||a.name.localeCompare(b.name));
  const start=eligible.length?offset%eligible.length:0;
  const picks=[...eligible.slice(start),...eligible.slice(0,start)].slice(0,3);
  return <details className="native-section evening-picks">
    <summary><Compass size={16} aria-hidden="true"/> {t('Во что сыграть сегодня?')}</summary>
    <div className="native-actions">
      <label className="native-field">{t('Подбор из библиотеки')}
        <select value={activePreference} onChange={event=>{setPreference(event.target.value as Preference);setOffset(0);}}>
          <option value="any">{t('Любая установленная игра')}</option>
          {allowCatalogue&&<option value="coop">{t('Кооп')}</option>}
          <option value="stale">{t('Давно не играл')}</option>
          <option value="unplayed">{t('Ещё не запускал')}</option>
        </select>
      </label>
      {eligible.length>3&&<button className="button" onClick={()=>setOffset(value=>value+3)}>
        {t('Другие варианты')}
      </button>}
    </div>
    {preference==='coop'&&!catalogue&&allowCatalogue?<p role="status">
      {t(catalogueError?'Данные о коопе недоступны':'Загрузка рекомендаций')}
    </p>:picks.length>0?picks.map(game=><div className="native-row" key={game.id}>
      <strong>{game.name}</strong>
      <button className="button" aria-label={t('Играть')+' '+game.name} disabled={busy}
        onClick={()=>onLaunch(game)}><Play size={14}/>{t('Играть')}</button>
    </div>):<p>{t('Нет игр для этого варианта')}</p>}
  </details>;
}
