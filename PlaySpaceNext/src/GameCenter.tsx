import {useState, type ReactNode} from 'react';
import {ArrowLeft, ArrowUpRight, Clock3, Gamepad2, Play, Trophy} from 'lucide-react';
import {t,currentLanguage,playtime} from './i18n';
import {Artwork,canPlay,isInstalled} from './LibraryCards';
import {enabled} from './remote';
import type {Game} from './types';

export type GameSection='overview'|'mods'|'graphics'|'performance'|'saves'|'game';
export function GameCenter({game,disabled,onBack,onLaunch,onStore,renderSection}:{
  game:Game;disabled:boolean;onBack:()=>void;onLaunch:()=>void;onStore:()=>void;
  renderSection:(id:Exclude<GameSection,'overview'>)=>ReactNode
}){
  const [section,setSection]=useState<GameSection>('overview');
  const installed=isInstalled(game);
  const tabs=[
    {id:'overview',label:'Обзор',available:true},
    {id:'mods',label:'Моды',available:installed&&enabled('mods')},
    {id:'graphics',label:'Графика',available:installed&&enabled('graphics')},
    {id:'performance',label:'Производительность',available:enabled('performance')},
    {id:'saves',label:'Сохранения',available:installed&&enabled('saves')},
    {id:'game',label:'Параметры игры',available:true},
  ] as const;
  const lastPlayed=game.lastLaunchUtc?new Date(game.lastLaunchUtc).toLocaleDateString(currentLanguage(),
    {day:'numeric',month:'short',year:'numeric'}):t('Ещё не запускалась');
  const active=tabs.some(tab=>tab.id===section&&tab.available)?section:'overview';
  return <section className="game-center" aria-label={t('Центр игры')+' · '+game.name}>
    <button className="button back-link" onClick={onBack}><ArrowLeft size={16}/>{t('Библиотека')}</button>
    <header className="game-hero">
      <div className="hero-backdrop"><Artwork id={game.steamAppId} gameId={game.id} revision={game.customArtwork??''} name={game.name} hero/></div>
      <div className="hero-shade"/>
      <div className="game-center-intro">
        <div className="game-center-poster"><Artwork id={game.steamAppId} gameId={game.id} revision={game.customArtwork??''} name={game.name} portrait/></div>
        <div>
          <p className="game-center-source">{t(game.source)} · {t(installed?'Установлена':'Не установлена')}</p>
          <h1>{game.name}</h1>
          <div className="hero-actions">
            {installed&&canPlay(game)&&<button className="button primary play" disabled={disabled} onClick={onLaunch}><Play size={18} fill="currentColor"/>{t('Играть')}</button>}
            {!!game.steamAppId&&<button className="button" disabled={disabled} onClick={onStore}>{t('Открыть в Steam')}<ArrowUpRight size={15}/></button>}
          </div>
        </div>
      </div>
    </header>
    <nav className="workspace-tabs game-tabs" aria-label={t('Центр игры')}>
      {tabs.filter(tab=>tab.available).map(tab=><button key={tab.id} aria-current={tab.id===active?'page':undefined}
        className={tab.id===active?'selected':''} onClick={()=>setSection(tab.id)}>{t(tab.label)}</button>)}
    </nav>
    {active==='overview'?<><div className="game-stats">
      <div><Clock3 size={19}/><span><small>{t('ВРЕМЯ В ИГРЕ')}</small><strong>{playtime(game.playedSeconds,game.playtime==='время не загружено')}</strong></span></div>
      <div><Gamepad2 size={19}/><span><small>{t('ПОСЛЕДНИЙ ЗАПУСК')}</small><strong>{lastPlayed}</strong></span></div>
      {!!game.steamAppId&&<div><Trophy size={19}/><span><small>{t('ДОСТИЖЕНИЯ')}</small><strong>{game.achievementSummary||t('Нет данных')}</strong></span></div>}
    </div><dl className="game-properties">
      <div><dt>{t('Платформа')}</dt><dd>Windows</dd></div>
      {!!game.steamAppId&&<div><dt>Steam App ID</dt><dd>{game.steamAppId}</dd></div>}
      {!!game.exePath&&<div><dt>{t('Путь запуска')}</dt><dd>{game.exePath}</dd></div>}
    </dl></>:renderSection(active)}
  </section>;
}
