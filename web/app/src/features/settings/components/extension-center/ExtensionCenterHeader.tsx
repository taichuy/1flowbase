import type { ReactNode } from 'react';
import { useNavigate } from '@tanstack/react-router';
import { Segmented, Tabs, Typography } from 'antd';
import { useTranslation } from 'react-i18next';
import type { SettingsExtensionCenterCategory } from '../../api/extensions/extensions';
import {
  normalizeDiscoverCategory,
  type DiscoverCategoryKey
} from '../../pages/settings-page/extension-center-presentation';
import { i18nText } from '../../../../shared/i18n/text';
import './extension-center.css';

export function ExtensionCenterHeader({
  activeCategory,
  toolbar,
  subbar
}: {
  activeCategory: SettingsExtensionCenterCategory;
  toolbar?: ReactNode;
  subbar?: ReactNode;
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

  return (
    <div className="ext-center__chrome">
      <div className="ext-center__topbar">
        <div className="ext-center__topbar-left">
          <Segmented
            value={mode}
            options={[
              {
                value: 'installed',
                label: t('auto.network_center_proxy_plugin_installed')
              },
              {
                value: 'discover',
                label: t('extension_market.mode_discover')
              }
            ]}
            onChange={(nextMode) => {
              if (nextMode === 'installed') {
                navigateCategory('installed');
              } else {
                navigateCategory('discover');
              }
            }}
          />
        </div>
        {toolbar ? (
          <div className="ext-center__topbar-right">{toolbar}</div>
        ) : null}
      </div>

      {mode === 'discover' ? (
        <Tabs
          activeKey={activeDiscoverTab}
          tabBarExtraContent={domainManagementLink}
          onChange={(key) => {
            const nextCategory =
              key === 'plugins'
                ? 'plugins'
                : (key as SettingsExtensionCenterCategory);
            navigateCategory(nextCategory);
          }}
          items={[
            {
              key: 'discover',
              label: t('auto.api_key_status_all')
            },
            {
              key: 'plugins',
              label: t('auto.plugin_permissions')
            },
            {
              key: 'application-templates',
              label: t('auto.application_templates')
            },
            {
              key: 'agent-flow',
              label: t('extension_market.tab_agent_flow')
            },
            {
              key: 'mcp',
              label: t('extension_market.tab_mcp')
            },
            {
              key: 'i18n',
              label: t('auto.translation_catalog_title')
            },
            {
              key: 'ui-components',
              label: t('auto.ui_components')
            },
            {
              key: 'model-pricing',
              label: t('auto.billing_vendor_model_pricing')
            }
          ]}
        />
      ) : null}

      {subbar ? <div className="ext-center__subbar">{subbar}</div> : null}
    </div>
  );
}
