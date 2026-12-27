import TranslationOutlined from '@ant-design/icons/es/icons/TranslationOutlined';
import { Menu } from 'antd';
import { useTranslation } from 'react-i18next';

import { useLanguageSelection } from './shell-surfaces/use-language-selection';

export function LanguageChromeMenu() {
  const { t } = useTranslation('appShell');
  const { canUpdatePreferences, selectLanguage } = useLanguageSelection();
  return (
    <Menu
      className="app-shell-language-menu"
      mode="horizontal"
      selectable={false}
      onClick={({ key }) => selectLanguage(key)}
      items={[
        {
          key: 'language',
          disabled: !canUpdatePreferences,
          label: (
            <span
              className="app-shell-language-block"
              aria-label={t('language.trigger')}
            >
              <TranslationOutlined />
              <span className="app-shell-language-label">
                {t('language.current')}
              </span>
            </span>
          ),
          popupClassName: 'app-shell-language-popup',
          children: [
            {
              key: 'zh_Hans',
              label: t('language.zh_hans')
            },
            {
              key: 'en_US',
              label: t('language.en_us')
            }
          ]
        }
      ]}
      disabledOverflow
    />
  );
}
