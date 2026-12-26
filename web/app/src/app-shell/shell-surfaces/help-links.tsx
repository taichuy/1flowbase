import FileTextOutlined from '@ant-design/icons/es/icons/FileTextOutlined';
import GithubOutlined from '@ant-design/icons/es/icons/GithubOutlined';
import SafetyCertificateOutlined from '@ant-design/icons/es/icons/SafetyCertificateOutlined';
import type { ReactNode } from 'react';
import { i18nText } from '../../shared/i18n/text';

export const helpLinks = () => [
  {
    key: 'github',
    label: 'github',
    icon: <GithubOutlined />,
    href: 'https://github.com/taichuy/1flowbase'
  },
  {
    key: 'docs',
    label: i18nText('appShell', 'auto.documentation'),
    icon: <FileTextOutlined />,
    href: 'https://1flowbase.taichuy.com/docs/'
  },
  {
    key: 'license',
    label: i18nText('appShell', 'auto.license_agreement'),
    icon: <SafetyCertificateOutlined />,
    href: 'https://1flowbase.taichuy.com/license/'
  }
] satisfies Array<{
  key: string;
  label: string;
  icon: ReactNode;
  href: string;
}>;
