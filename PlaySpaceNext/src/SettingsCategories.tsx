import {useState,type ReactNode} from 'react';
import {Search} from 'lucide-react';
import {t} from './i18n';

export interface SettingsGroup {id:string;title:string;labels:string[];content:ReactNode}
export function SettingsCategories({groups}:{groups:SettingsGroup[]}){
  const [query,setQuery]=useState('');
  const [selected,setSelected]=useState(groups[0]?.id);
  const search=query.trim().toLocaleLowerCase();
  const shown=groups.filter(group=>search?[group.title,...group.labels].some(label=>
    [label,t(label)].some(text=>text.toLocaleLowerCase().includes(search))):group.id===selected);
  return <section aria-label={t('Настройки')}>
    <label className="search settings-search"><Search size={16}/><input aria-label={t('Поиск по настройкам')}
      placeholder={t('Поиск по настройкам')} value={query} onChange={event=>setQuery(event.target.value)}/></label>
    {!search&&<nav className="workspace-tabs" aria-label={t('Категории настроек')}>
      {groups.map(group=><button key={group.id} aria-current={group.id===selected?'page':undefined}
        className={group.id===selected?'selected':''} onClick={()=>setSelected(group.id)}>{t(group.title)}</button>)}
    </nav>}
    <div className="settings-sections">
      {shown.map(group=><section key={group.id} className="settings-sheet">
        <header className="settings-sheet-heading"><h2>{t(group.title)}</h2></header>
        {group.content}
      </section>)}
      {!shown.length&&<p role="status">{t('Ничего не найдено')}</p>}
    </div>
  </section>;
}
