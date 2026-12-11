import {memo, useEffect, useRef, useState} from 'react';
import {ArrowUpRight, CircleEllipsis, Gamepad2, Play, Settings2, Star} from 'lucide-react';
import {artwork} from './api';
import {playtime, t, useLanguage} from './i18n';
import type {Game} from './types';

export const canPlay=(game:Game)=>game.launchable??Boolean(game.exePath||game.steamAppId);
export const isInstalled=(game:Game)=>game.installed??Boolean(game.exePath);

export const Artwork=memo(function Artwork({id,portrait=false,hero=false,name,gameId,revision=''}:{
  id:string;portrait?:boolean;hero?:boolean;name:string;gameId?:string;revision?:string
}){
  const [url,setUrl]=useState<string|null>(null);
  const placeholder=useRef<HTMLSpanElement>(null);
  useEffect(()=>{
    let active=true;
    let retry:number|undefined;
    let observer:IntersectionObserver|undefined;
    const load=()=>void artwork(id,portrait,hero,gameId?{id:gameId,revision}:undefined,name).then(next=>{
      if(!active)return;
      if(next)setUrl(next);
      else if(retry===undefined)retry=window.setTimeout(()=>load(),31000);
    });
    setUrl(null);
    const target=placeholder.current;
    if(hero||!target||!('IntersectionObserver' in window))load();
    else{
      observer=new IntersectionObserver(entries=>{
        if(!entries.some(entry=>entry.isIntersecting))return;
        observer?.disconnect();
        load();
      },{rootMargin:'220px'});
      observer.observe(target);
    }
    return ()=>{active=false;observer?.disconnect();clearTimeout(retry);};
  },[id,portrait,hero,name,gameId,revision]);
  return <span className="art-frame" ref={placeholder}>
    {url?<img src={url} alt="" decoding="async" onError={()=>setUrl(null)}/>:<span className="art-fallback" aria-hidden="true">
      <img src="/playspace.png" alt=""/><span>{name}</span>
    </span>}
  </span>;
});

export const GameCard=memo(function GameCard({game,rows,disabled,onOpen,onLaunch,onPin,onSettings,onStore}:{
  game:Game;rows:boolean;disabled:boolean;onOpen:(id:string)=>void;onLaunch:(game:Game)=>void;
  onPin:(game:Game)=>void;onSettings:(id:string)=>void;onStore:(game:Game)=>void;
}){
  useLanguage();
  const installed=isInstalled(game);
  const menu=useRef<HTMLDetailsElement>(null);
  useEffect(()=>{
    const details=menu.current;
    if(!details)return;
    const outside=(event:PointerEvent)=>{if(details.open&&!details.contains(event.target as Node))details.open=false;};
    const toggle=()=>{if(details.open)document.addEventListener('pointerdown',outside);else document.removeEventListener('pointerdown',outside);};
    details.addEventListener('toggle',toggle);
    return ()=>{details.removeEventListener('toggle',toggle);document.removeEventListener('pointerdown',outside);};
  },[]);
  const close=()=>{if(menu.current)menu.current.open=false;};
  return <article className="game-card" onContextMenu={event=>{
    if(!menu.current)return;
    event.preventDefault();menu.current.open=true;menu.current.querySelector('summary')?.focus();
  }}>
    <button className="game-open" onClick={()=>onOpen(game.id)} aria-label={game.name}
      onDoubleClick={()=>installed&&canPlay(game)&&!disabled&&onLaunch(game)}>
      <span className="cover"><Artwork id={game.steamAppId} gameId={game.id} revision={game.customArtwork??''} name={game.name} portrait={!rows}/></span>
      <span className="game-caption">
        <strong title={game.name}>{game.name}</strong>
        <span className="game-meta">{t(game.source)}<i/>{t(installed?'Установлена':'Не установлена')}</span>
        {rows&&<span className="game-row-time">{playtime(game.playedSeconds,game.playtime==='время не загружено')}{game.achievementSummary&&' · '+game.achievementSummary}</span>}
      </span>
    </button>
    <div className="card-overlays">
      <button className={`pin ${game.isPinned?'pinned':''}`} aria-label={t(game.isPinned?'Открепить ':'Закрепить ')+game.name}
        title={t(game.isPinned?'Открепить ':'Закрепить ')+game.name} disabled={disabled} onClick={()=>onPin(game)}>
        <Star size={15} fill={game.isPinned?'currentColor':'none'}/>
      </button>
      <details className="card-menu" ref={menu} onKeyDown={event=>{
        if(event.key==='Escape'){close();menu.current?.querySelector('summary')?.focus();}
      }}>
        <summary aria-label={t('Действия с игрой')+' · '+game.name} title={t('Действия с игрой')}><CircleEllipsis size={18}/></summary>
        <div className="card-menu-actions">
          <button onClick={()=>{close();onOpen(game.id);}}><Gamepad2 size={15}/>{t('Центр игры')}</button>
          <button disabled={disabled} onClick={()=>{close();onPin(game);}}><Star size={15}/>{t(game.isPinned?'Убрать из избранного':'В избранное')}</button>
          <button disabled={disabled} onClick={()=>{close();onSettings(game.id);}}><Settings2 size={15}/>{t('Параметры игры')}</button>
          {!!game.steamAppId&&<button disabled={disabled} onClick={()=>{close();onStore(game);}}><ArrowUpRight size={15}/>{t('Открыть в Steam')}</button>}
        </div>
      </details>
      {installed&&canPlay(game)?<button className="card-play" title={t('Играть')+' · '+game.name}
        aria-label={t('Играть')+' · '+game.name} disabled={disabled} onClick={()=>onLaunch(game)}><Play size={14} fill="currentColor"/></button>:
        !!game.steamAppId&&<button className="card-play card-store" title={t('Открыть в Steam')} aria-label={t('Открыть в Steam')+' · '+game.name}
          disabled={disabled} onClick={()=>onStore(game)}><ArrowUpRight size={15}/></button>}
    </div>
  </article>;
});
