import {useEffect, useState} from 'react';
import {Copy, Maximize, Minus, Square, X} from 'lucide-react';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {desktop,request} from './api';
import {t} from './i18n';

export function WindowControls({onError}:{onError:(message:string)=>void}){
  const [maximized,setMaximized]=useState(false);
  const [full,setFull]=useState(false);
  useEffect(()=>{
    if(!desktop)return;
    const win=getCurrentWindow();
    let mounted=true;
    const update=()=>{void Promise.all([win.isMaximized(),win.isFullscreen()]).then(([max,fullscreen])=>{
      if(mounted){setMaximized(max);setFull(fullscreen);}
    }).catch(()=>{});};
    update();
    const listener=win.onResized(update);
    return ()=>{mounted=false;void listener.then(stop=>stop()).catch(()=>{});};
  },[]);
  function action(name:string){
    void request('window_action',{action:name,enabled:!full}).catch(()=>onError(t('Не удалось изменить состояние окна.')));
  }
  useEffect(()=>{
    if(!desktop)return;
    function key(event:KeyboardEvent){
      if(event.key==='F11'){event.preventDefault();action('fullscreen');}
    }
    window.addEventListener('keydown',key);
    return ()=>window.removeEventListener('keydown',key);
  },[full,onError]);
  if(!desktop)return null;
  const MaxIcon=maximized?Copy:Square;
  return <div className="window-controls" role="group" aria-label={t('Управление окном')}>
    <button aria-pressed={full} aria-label={t('Полноэкранный режим')} title={t('Полноэкранный режим')+' (F11)'} onClick={()=>action('fullscreen')}><Maximize size={13}/></button>
    <button aria-label={t('Свернуть окно')} title={t('Свернуть окно')} onClick={()=>action('minimize')}><Minus size={16}/></button>
    <button aria-label={t(maximized?'Восстановить окно':'Развернуть окно')} title={t(maximized?'Восстановить окно':'Развернуть окно')}
      onClick={()=>action('maximize')}><MaxIcon size={13}/></button>
    <button className="window-close" aria-label={t('Закрыть окно')} title={t('Закрыть окно')} onClick={()=>action('close')}><X size={16}/></button>
  </div>;
}
