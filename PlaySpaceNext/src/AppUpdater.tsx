import {createContext, useContext, useEffect, useState, type ReactNode} from 'react';
import {ArrowDownToLine, LoaderCircle} from 'lucide-react';
import {version} from '../package.json';
import {desktop, request} from './api';
import {runToolAction} from './analytics';
import {bilingual as b} from './diagnosticsText';
import {t} from './i18n';
import {UpdateSession, type UpdateReply, type UpdateState} from './updateSession';
import './app-updater.scss';

interface UpdateContextValue {
  session:UpdateSession;
  state:UpdateState;
  offline:boolean;
  playing:boolean;
  showSettings:(open:boolean)=>void;
}
const Updates = createContext<UpdateContextValue | null>(null);

export function UpdateProvider({ready, offline, playing, children}:{
  ready:boolean; offline:boolean; playing:boolean; children:ReactNode;
}) {
  const [state, setState] = useState<UpdateState>({phase:'idle'});
  const [session] = useState(()=>new UpdateSession(
    (payload, background)=>{
      const run = ()=>request<UpdateReply>('app_update', payload);
      return background ? run() : runToolAction('app_update', payload.action, run);
    },
    setState,
  ));
  const [dismissed, dismiss] = useState('');
  const [inSettings, showSettings] = useState(false);
  useEffect(()=>{
    if (!desktop || !ready || offline) return;
    const online = ()=>void session.reconnect();
    window.addEventListener('online', online);
    void session.start();
    return ()=>{
      window.removeEventListener('online', online);
      session.stop();
    };
  },[session, ready, offline]);

  return <Updates.Provider value={{session, state, offline, playing, showSettings}}>
    {!offline && !inSettings && 'release' in state &&
      (state.release.version !== dismissed || state.phase === 'installing') &&
      <section className="app-update-banner" aria-label={t('Обновления PlaySpace')}>
        <ArrowDownToLine aria-hidden="true" size={21}/>
        <div className="app-update-copy" role="status">
          <strong>{b('Доступно обновление PlaySpace', 'PlaySpace update available')} {state.release.version}</strong>
          <span>{updateMessage(state,playing)}</span>
        </div>
        <div className="app-update-actions">
          <UpdateAction state={state} session={session} playing={playing}/>
          {state.phase!=='installing' && <button className="button" onClick={()=>dismiss(state.release.version)}>
            {b('Позже','Later')}
          </button>}
        </div>
      </section>}
    {children}
  </Updates.Provider>;
}

function updateMessage(state:UpdateState, playing:boolean) {
  switch (state.phase) {
    case 'checking': return b('Проверяем обновления…', 'Checking for updates…');
    case 'installing': return b('Загружаем и проверяем обновление…', 'Downloading and verifying the update…');
    case 'current': return b('Установлена последняя версия.', 'PlaySpace is up to date.');
    case 'unconfigured': return t('Локальная сборка. Канал подписанных обновлений пока не настроен.');
    case 'checkError': return b('Не удалось проверить обновления. Попробуйте ещё раз.', 'Could not check for updates. Please try again.');
    case 'installError': return b('Не удалось установить обновление. Проверьте обновления ещё раз.', 'Update failed. Check for updates again.');
    case 'cancelled': return b('Загрузка отменена.', 'Download cancelled.');
    case 'available': return playing ? b('Закройте игру перед установкой.', 'Close the game before installing.')
      : b('После установки лаунчер перезапустится.', 'PlaySpace will restart after installation.');
    default: return '';
  }
}

function UpdateAction({state, session, playing}:Pick<UpdateContextValue,'state'|'session'|'playing'>) {
  if (state.phase==='installing') return <LoaderCircle aria-hidden="true" className="spin" size={18}/>;
  if (state.phase==='available') return <button className="button primary" disabled={playing}
    onClick={()=>void session.install(state.release.version)}>{t('Загрузить и установить')}</button>;
  return <button className="button" disabled={state.phase==='checking'}
    onClick={()=>void session.check()}>{t('Проверить обновления')}</button>;
}

export function AppUpdater() {
  const {state, session, offline, playing, showSettings} = useContext(Updates)!;
  useEffect(()=>{
    showSettings(true);
    return ()=>showSettings(false);
  },[showSettings]);
  return <section className="native-section app-update-settings">
    <h3>{t('Обновления PlaySpace')}</h3>
    <p>{b('Установлена версия','Installed version')} {version}</p>
    {!offline && 'release' in state && <div>
      <h3>PlaySpace {state.release.version}</h3>
      {state.release.notes && <p className="app-update-notes">{state.release.notes}</p>}
    </div>}
    <p role="status">{offline?t('Офлайн-режим'):updateMessage(state,playing)}</p>
    {!offline && state.phase!=='unconfigured' && <div className="app-update-actions">
      <UpdateAction state={state} session={session} playing={playing}/>
      {state.phase==='available' && <button className="button"
        onClick={()=>void session.check()}>{t('Проверить обновления')}</button>}
    </div>}
  </section>;
}
