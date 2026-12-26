import { registerHostBack } from '../../shared/surface/host-control';
import { ensureApplicationNamespaces } from '../../shared/i18n/app-i18n';
import { useState, type ReactNode } from 'react';
import { Link } from '@tanstack/react-router';
import { useQuery } from '@tanstack/react-query';
import { MobilePage } from './MobilePage';
import { useMobilePage } from './navigation-context';
import { accountPresentation, type AccountPanel } from '../../shared/surface';
import { App, Avatar, Drawer, Input } from 'antd';
import { useTranslation } from 'react-i18next';
import type { ConsoleWorkspaceSummary } from '@1flowbase/api-client';
import UserOutlined from '@ant-design/icons/es/icons/UserOutlined';
import ApartmentOutlined from '@ant-design/icons/es/icons/ApartmentOutlined';
import SwapOutlined from '@ant-design/icons/es/icons/SwapOutlined';
import SettingOutlined from '@ant-design/icons/es/icons/SettingOutlined';
import TranslationOutlined from '@ant-design/icons/es/icons/TranslationOutlined';
import CloudServerOutlined from '@ant-design/icons/es/icons/CloudServerOutlined';
import QuestionCircleOutlined from '@ant-design/icons/es/icons/QuestionCircleOutlined';
import RightOutlined from '@ant-design/icons/es/icons/RightOutlined';
import CheckOutlined from '@ant-design/icons/es/icons/CheckOutlined';
import { useAuthStore } from '../../state/auth-store';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../../state/navigation-query-scope';
import {
  fetchSettingsConsoleNavigation,
  settingsConsoleNavigationQueryKey
} from '../../features/settings/api/console-navigation';
import { settingsSectionItemsFromConsoleNavigation } from '../../features/settings/lib/settings-sections';
import { mobile } from '../../features/frontstage/lib/native-modules/mobile/runtime';
import { useLanguageSelection } from '../shell-surfaces/use-language-selection';
import { helpLinks } from '../shell-surfaces/help-links';
import type { surfaceMenuItems } from '../shell-surfaces/shell-menu';
import './mobile-profile.css';

interface Props {
  label: string;
  workspaces: ConsoleWorkspaceSummary[];
  busy: boolean;
  hideHelp?: boolean;
  routed: boolean;
  surfaces: ReturnType<typeof surfaceMenuItems>;
  select: (key: string) => void;
}
function row(icon: ReactNode, label: string, value?: string, action = true) {
  return (
    <>
      {icon}
      <span>{label}</span>
      <span className="mobile-row-value">{value}</span>
      {action && <RightOutlined className="mobile-row-arrow" />}
    </>
  );
}
export function MobileProfile({
  label,
  workspaces,
  busy,
  hideHelp,
  routed,
  surfaces,
  select
}: Props) {
  const { t, i18n } = useTranslation('appShell');
  const { modal, message } = App.useApp();
  const { actor, me, availableRoles } = useAuthStore();
  const scope = useAuthStore(selectNavigationQueryScope);
  const { data } = useQuery({
    queryKey: [...settingsConsoleNavigationQueryKey, scope],
    queryFn: fetchSettingsConsoleNavigation,
    staleTime: navigationQueryStaleTime
  });
  const sections = data ? settingsSectionItemsFromConsoleNavigation(data) : [];
  const { t: settingsT } = useTranslation('settings');
  const [filter, setFilter] = useState('');
  const { canUpdatePreferences, selectLanguage } = useLanguageSelection();
  const { panel, open, close } = useMobilePage();
  const labels = useQuery({
    queryKey: ['mobile-settings-labels', i18n.language],
    enabled: panel === 'admin',
    queryFn: async () => {
      await ensureApplicationNamespaces(['settings']);
      return true;
    },
    staleTime: Infinity
  });
  const workspace = workspaces.find(
    (w) => w.id === actor?.current_workspace_id
  );
  const role = availableRoles.find(
    (r) => r.code === actor?.effective_display_role
  );
  const language = (i18n.resolvedLanguage ?? i18n.language).startsWith('zh')
    ? 'zh_Hans'
    : 'en_US';
  const languages = {
    zh_Hans: t('language.zh_hans'),
    en_US: t('language.en_us')
  };
  const titles = {
    admin: t('dock.settings'),
    workspace: t('auto.current_workspace'),
    role: t('auto.current_role'),
    language: t('dock.language'),
    help: t('dock.help')
  };
  function link(to: string, children: ReactNode, className = 'mobile-row') {
    return routed ? (
      <Link
        key={to}
        to={to}
        state={(prev) => ({ ...prev, fromMobileMe: true })}
        className={className}
      >
        {children}
      </Link>
    ) : (
      <a key={to} href={to} className={className}>
        {children}
      </a>
    );
  }
  function picker(
    key: AccountPanel,
    icon: ReactNode,
    value?: string,
    enabled = true
  ) {
    return (
      <button
        type="button"
        className="mobile-row"
        disabled={!enabled || busy}
        onClick={() => {
          setFilter('');
          open(key);
        }}
      >
        {row(icon, titles[key], value, enabled)}
      </button>
    );
  }
  function choice(key: string, name: string, current: boolean) {
    return (
      <button
        type="button"
        className="mobile-row"
        key={key}
        aria-pressed={current}
        disabled={busy || (panel === 'language' && !canUpdatePreferences)}
        onClick={() => {
          if (current) {
            close();
            return;
          }
          if (panel === 'language') {
            if (!canUpdatePreferences) return;
            selectLanguage(key);
            close();
          } else select(key);
        }}
      >
        {name}
        {current && <CheckOutlined />}
      </button>
    );
  }
  const choices =
    panel &&
    (panel === 'workspace' ? (
      <WorkspaceList
        workspaces={workspaces}
        current={workspace?.id}
        choice={choice}
      />
    ) : (
      <div className="mobile-row-group">
        {panel === 'admin' &&
          labels.data &&
          sections.flatMap((item) => {
            const label = settingsT(item.label_key);
            return label.toLocaleLowerCase().includes(filter.trim().toLocaleLowerCase())
              ? [link(item.to, row(null, label))]
              : [];
          })}
        {panel === 'role' &&
          availableRoles.map((r) =>
            choice(`role:${r.code}`, r.name, r.code === role?.code)
          )}
        {panel === 'language' &&
          Object.entries(languages).map(([key, name]) =>
            choice(key, name, key === language)
          )}
        {panel === 'help' &&
          !hideHelp &&
          helpLinks().map((item) => (
            <a
              key={item.key}
              className="mobile-row"
              href={item.href}
              target="_blank"
              rel="noreferrer"
            >
              {row(item.icon, item.label)}
            </a>
          ))}
      </div>
    ));
  if (panel && accountPresentation[panel] === 'page')
    return (
      <MobilePage title={titles[panel]}>
        <div className="mobile-choices">
          {panel === 'admin' && (
            <Input
              allowClear
              size="large"
              aria-label={t('dock.search_settings')}
              placeholder={t('dock.search_settings')}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              style={{ marginBottom: 12 }}
            />
          )}
          {panel === 'admin' && labels.isError
            ? t('dock.unavailable')
            : choices}
        </div>
      </MobilePage>
    );
  return (
    <section
      className="mobile-profile"
      aria-label={t('dock.me')}
      data-guide-target="topbar-account-menu"
    >
      {link(
        '/me/profile',
        <>
          <Avatar
            style={{ fontSize: 30 }}
            size={72}
            src={me?.avatar_url || undefined}
          >
            {Array.from(label)[0]?.toUpperCase()}
          </Avatar>
          <strong>{label}</strong>
          {actor?.account && actor.account !== label && (
            <span>{actor.account}</span>
          )}
        </>,
        'mobile-identity'
      )}
      <div className="mobile-row-group">
        {link('/me/profile', row(<UserOutlined />, t('dock.profile')))}
        {workspaces.length > 0 &&
          picker('workspace', <ApartmentOutlined />, workspace?.name)}
        {picker(
          'role',
          <SwapOutlined />,
          role?.name ?? actor?.effective_display_role,
          availableRoles.length > 0
        )}
      </div>
      <div className="mobile-row-group">
        {sections.length > 0 && picker('admin', <SettingOutlined />)}
        {picker(
          'language',
          <TranslationOutlined />,
          languages[language],
          canUpdatePreferences
        )}
        <button
          type="button"
          className="mobile-row"
          onClick={() =>
            void mobile.settings.open().catch((error) => {
              if (error?.message !== 'cancelled')
                void message.error(t('dock.unavailable'));
            })
          }
        >
          {row(<CloudServerOutlined />, t('dock.server'))}
        </button>
      </div>
      {(!hideHelp || surfaces.length > 0) && (
        <div className="mobile-row-group">
          {!hideHelp && picker('help', <QuestionCircleOutlined />)}
          {surfaces.map((s) => (
            <button
              type="button"
              key={s.key}
              className="mobile-row"
              onClick={() => select(s.key)}
            >
              {row(s.icon, s.label)}
            </button>
          ))}
        </div>
      )}
      <button
        type="button"
        className="mobile-sign-out"
        onClick={() => {
          const dialog = modal.confirm({
            title: t('dock.confirm_logout'),
            centered: true,
            okText: t('auto.logout'),
            cancelText: t('dock.cancel'),
            okButtonProps: { danger: true },
            onOk: () => select('sign-out'),
            afterClose: () => off()
          });
          const off = registerHostBack(() => {
            dialog.destroy();
            off();
            return true;
          });
        }}
      >
        {t('auto.logout')}
      </button>
      <Drawer
        open={!!panel}
        placement="bottom"
        size="auto"
        title={panel && titles[panel]}
        closable={{ placement: 'end' }}
        onClose={close}
        styles={{
          wrapper: { maxHeight: '80dvh' },
          section: { borderRadius: '20px 20px 0 0' },
          body: { padding: '8px 12px calc(12px + env(safe-area-inset-bottom))' }
        }}
      >
        {choices}
      </Drawer>
    </section>
  );
}

function WorkspaceList({
  workspaces,
  current,
  choice
}: {
  workspaces: ConsoleWorkspaceSummary[];
  current?: string;
  choice: (key: string, name: string, current: boolean) => ReactNode;
}) {
  const { t } = useTranslation('appShell');
  const [filter, setFilter] = useState('');
  const query = filter.trim().toLocaleLowerCase();
  const visible = workspaces.filter((w) =>
    w.name.toLocaleLowerCase().includes(query)
  );
  const active = visible.find((w) => w.id === current);
  const others = visible.filter((w) => w.id !== current);
  return (
    <>
      <Input
        size="large"
        allowClear
        type="search"
        placeholder={t('dock.search_workspace')}
        aria-label={t('dock.search_workspace')}
        value={filter}
        onChange={(event) => setFilter(event.target.value)}
      />
      {active && (
        <>
          <h2>{t('dock.current_workspace')}</h2>
          <div className="mobile-row-group">
            {choice(`workspace:${active.id}`, active.name, true)}
          </div>
        </>
      )}
      {others.length > 0 && (
        <>
          <h2>{t('dock.other_workspaces')}</h2>
          <div className="mobile-row-group">
            {others.map((w) => choice(`workspace:${w.id}`, w.name, false))}
          </div>
        </>
      )}
      {!visible.length && <p role="status">{t('dock.no_workspace')}</p>}
    </>
  );
}
