import {useRef, useState, type MouseEvent} from 'react';
import {ArrowUpRight, Heart, LoaderCircle, MessageCircle} from 'lucide-react';
import {desktop} from './api';
import {t, useLanguage} from './i18n';
import {openProjectLink, useRemote} from './remote';

type LinkId = 'support' | 'donate' | 'offer';

function useProjectLink(onError: (message: string) => void) {
  const language = useLanguage();
  const remote = useRemote();
  const [opening, setOpening] = useState<LinkId | null>(null);
  const pending = useRef(false);

  async function openLink(event: MouseEvent<HTMLAnchorElement>, id: LinkId) {
    if (!desktop) return;
    event.preventDefault();
    if (pending.current) return;
    pending.current = true;
    setOpening(id);
    onError('');
    try {
      await openProjectLink(id, language);
    } catch {
      onError(t('Не удалось открыть ссылку. Проверь браузер по умолчанию и попробуй ещё раз.'));
    } finally {
      pending.current = false;
      setOpening(null);
    }
  }

  function anchor(id: LinkId) {
    return {
      href: remote.config.links[id][language],
      target: '_blank',
      rel: 'noopener noreferrer',
      'aria-busy': opening === id,
      onClick: (event: MouseEvent<HTMLAnchorElement>) => void openLink(event, id),
      onAuxClick: (event: MouseEvent<HTMLAnchorElement>) => {
        if (event.button === 1) void openLink(event, id);
      },
    };
  }

  return {anchor, opening, canDonate: remote.config.features.donate !== false};
}

export function ProjectLinks({onError, onSupport}: {onError: (message: string) => void; onSupport: () => void}) {
  const {anchor, opening, canDonate} = useProjectLink(onError);
  return <section className="project-links" aria-label={t('Помощь и поддержка проекта')}>
    <a {...anchor('support')} className="project-link project-link-support" title={t('Написать в @PlaySpaceSupport_bot')}
      aria-label={t('Поддержка')} aria-describedby="project-link-support-description">
      <span className="project-link-icon" aria-hidden="true">
        {opening === 'support' ? <LoaderCircle size={19} className="spin"/> : <MessageCircle size={19}/>}
      </span>
      <span className="project-link-copy">
        <strong>{t('Поддержка')}</strong><small id="project-link-support-description">{t('Помощь в Telegram')}</small>
      </span>
      <ArrowUpRight size={13} className="project-link-arrow" aria-hidden="true"/>
    </a>
    {canDonate && <button type="button" className="project-link" onClick={onSupport}
      title={t('Поддержать проект')} aria-label={t('Поддержать проект')}>
      <span className="project-link-icon" aria-hidden="true"><Heart size={19}/></span>
      <span className="project-link-copy"><strong>{t('Поддержать проект')}</strong></span>
    </button>}
  </section>;
}

const principles = [
  'Полностью бесплатный функционал',
  'Без обязательных подписок',
  'Без платных преимуществ',
  'Без навязчивой рекламы',
  'Добровольная финансовая поддержка',
] as const;

export function ProjectSupport() {
  const [error, setError] = useState('');
  const {anchor, opening, canDonate} = useProjectLink(setError);
  return <section className="settings-stack" aria-labelledby="project-support-title">
    <div className="settings-sheet project-support-sheet">
      <header className="settings-sheet-heading">
        <Heart size={20} aria-hidden="true"/>
        <h2 id="project-support-title">{t('Добровольная поддержка PlaySpace')}</h2>
      </header>
      <p>{t('PlaySpace — полностью бесплатный проект, который развивается благодаря энтузиазму разработчиков и поддержке сообщества. Если вам нравится приложение, вы можете добровольно поддержать его дальнейшее развитие. Любая поддержка помогает нам улучшать PlaySpace и создавать новые возможности')}</p>
      <ul className="project-principles" aria-label={t('Принципы PlaySpace')}>
        {principles.map(principle => <li key={principle}>{t(principle)}</li>)}
      </ul>
      <div className="settings-actions project-support-actions">
        {canDonate ? <a {...anchor('donate')} className="button">
          {t('Поддержать через Robokassa')}
          {opening === 'donate' ? <LoaderCircle size={14} className="spin" aria-hidden="true"/> : <ArrowUpRight size={14} aria-hidden="true"/>}
        </a> : <p role="status">{t('Переводы временно недоступны.')}</p>}
        <a {...anchor('offer')} className="button">
          {t('Оферта и реквизиты')}
          {opening === 'offer' ? <LoaderCircle size={14} className="spin" aria-hidden="true"/> : <ArrowUpRight size={14} aria-hidden="true"/>}
        </a>
      </div>
      {error && <p className="notice error" role="alert">{error}</p>}
    </div>
  </section>;
}
