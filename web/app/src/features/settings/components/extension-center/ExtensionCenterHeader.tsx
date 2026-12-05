import type { ReactNode } from 'react';
import { useNavigate } from '@tanstack/react-router';
import { Typography } from 'antd';
import { useTranslation } from 'react-i18next';
import type { SettingsExtensionCenterCategory } from '../../api/extensions/extensions';
import {
  normalizeDiscoverCategory,
  type DiscoverCategoryKey
} from '../../pages/settings-page/extension-center-presentation';
import { i18nText } from '../../../../shared/i18n/text';
import './extension-center.css';

const DISCOVER_CATEGORY_ITEMS: ReadonlyArray<{
  key: DiscoverCategoryKey;
  labelKey: string;
}> = [
  { key: 'discover', labelKey: 'auto.api_key_status_all' },
  { key: 'plugins', labelKey: 'auto.plugin_permissions' },
  { key: 'application-templates', labelKey: 'auto.application_templates' },
  { key: 'agent-flow', labelKey: 'extension_market.tab_agent_flow' },
  { key: 'mcp', labelKey: 'extension_market.tab_mcp' },
  { key: 'i18n', labelKey: 'auto.translation_catalog_title' },
  { key: 'ui-components', labelKey: 'auto.ui_components' },
  { key: 'model-pricing', labelKey: 'auto.billing_vendor_model_pricing' }
];

export function ExtensionCenterHeader({
  activeCategory,
  toolbar,
  subbar,
  subbarExtra
}: {
  activeCategory: SettingsExtensionCenterCategory;
  toolbar?: ReactNode;
  subbar?: ReactNode;
  subbarExtra?: ReactNode;
}) {
  const navigate = useNavigate();
  const { t } = useTranslation('settings');
  const mode = activeCategory === 'installed' ? 'installed' : 'discover';
  const activeDiscoverTab: DiscoverCategoryKey =
    normalizeDiscoverCategory(activeCategory);

  const navigateCategory = (target: SettingsExtensionCenterCategory) => {
    void navigate({
      to: '/settings/extension-center/$category',
      params: { category: target },
      search: { q: undefined, cursor: undefined }
    });
  };

  const domainManagementLink =
    activeDiscoverTab === 'mcp' ? (
      <Typography.Link href="/settings/mcp-management?tab=instances">
        {t('auto.go_to_mcp_management')}
      </Typography.Link>
    ) : activeDiscoverTab === 'i18n' ? (
      <Typography.Link href="/settings/i18n">
        {t('auto.go_to_language_management')}
      </Typography.Link>
    ) : activeDiscoverTab === 'agent-flow' ? (
      <Typography.Link href="/templates">
        {t('auto.go_to_agent_flow_templates')}
      </Typography.Link>
    ) : activeDiscoverTab === 'ui-components' ? (
      <Typography.Link href="/settings/ui-management/components">
        {i18nText('settingsUiManagement', 'go_to_ui_management')}
      </Typography.Link>
    ) : null;

  const resolvedSubbarLeft =
    mode === 'discover' ? (
      <div className="ext-center__chips">
        {DISCOVER_CATEGORY_ITEMS.map((item) => (
          <button
            key={item.key}
            type="button"
            className="ext-center__chip"
            aria-pressed={activeDiscoverTab === item.key}
            onClick={() =>
              navigateCategory(item.key as SettingsExtensionCenterCategory)
            }
          >
            {t(item.labelKey)}
          </button>
        ))}
      </div>
    ) : (
      subbar
    );

  const hasSubbarRight = Boolean(subbarExtra || domainManagementLink);

  return (
    <div className="ext-center__chrome">
      <div className="ext-center__topbar">
        <div className="ext-center__mode-nav">
          <button
            type="button"
            className="ext-center__mode-btn"
            aria-pressed={mode === 'installed'}
            onClick={() => navigateCategory('installed')}
          >
            {t('auto.network_center_proxy_plugin_installed')}
          </button>
          <button
            type="button"
            className="ext-center__mode-btn"
            aria-pressed={mode === 'discover'}
            onClick={() => navigateCategory('discover')}
          >
            {t('extension_market.mode_discover')}
          </button>
        </div>
        {toolbar ? (
          <div className="ext-center__topbar-right">{toolbar}</div>
        ) : null}
      </div>

      {resolvedSubbarLeft || hasSubbarRight ? (
        <div className="ext-center__subbar">
          {resolvedSubbarLeft}
          {hasSubbarRight ? (
            <div className="ext-center__subbar-extra">
              {subbarExtra}
              {domainManagementLink}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
