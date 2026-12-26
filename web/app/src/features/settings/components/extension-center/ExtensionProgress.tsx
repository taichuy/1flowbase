import { useContext } from 'react';
import { ExtensionActivity } from '../../hooks/useExtensionActivity';
import { Space } from 'antd';
import LoadingOutlined from '@ant-design/icons/es/icons/LoadingOutlined';
import { useTranslation } from 'react-i18next';

export function RecoveringOperations() {
  const tasks = useContext(ExtensionActivity);
  return (
    <Space orientation="vertical" size="small">
      {Array.from(tasks, ([id, kind]) => (
        <Space key={id} wrap>
          <span>{id.replace(/^[^:]+:/, '@')}</span>
          <ExtensionProgress kind={kind} />
        </Space>
      ))}
    </Space>
  );
}

export function ExtensionProgress({ kind }: { kind: string }) {
  const { t } = useTranslation('settings');
  const labels: Record<string, string> = {
    enable: t('extension_market.enabling'),
    disable: t('extension_market.disabling'),
    switch_version: t('extension_market.switching'),
    upgrade: t('extension_market.upgrading'),
    uninstall: t('extension_market.removing'),
    install: t('extension_market.installing')
  };
  return (
    <output>
      <Space size={6}>
        <LoadingOutlined spin aria-hidden="true" />
        {labels[kind]}
      </Space>
    </output>
  );
}
