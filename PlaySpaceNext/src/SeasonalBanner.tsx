import {t} from './i18n';

export function SeasonalBanner() {
  return (
    <section className="winter-banner" aria-labelledby="winter-greeting">
      <div className="winter-banner-copy">
        <h2 id="winter-greeting">{t('С Новым годом!')}</h2>
        <p>{t('Пусть в новом году будет больше времени на любимые игры.')}</p>
      </div>
    </section>
  );
}
