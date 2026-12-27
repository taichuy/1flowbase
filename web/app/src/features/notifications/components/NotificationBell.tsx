import { Suspense, lazy, useState } from 'react';
import BellOutlined from '@ant-design/icons/es/icons/BellOutlined';
import { Badge, Button, Menu } from 'antd';
import { useTranslation } from 'react-i18next';
import { ensureApplicationNamespaces } from '../../../shared/i18n/app-i18n';
import { useNotificationInbox } from '../hooks/use-notification-inbox';
import './notification-bell.css';

const NotificationInboxDrawer = lazy(async () => {
  const [module] = await Promise.all([
    import('./NotificationInboxDrawer'),
    ensureApplicationNamespaces(['notifications'])
  ]);
  return { default: module.NotificationInboxDrawer };
});

export function NotificationBell({ dockLabel }: { dockLabel?: string } = {}) {
  const { t, i18n } = useTranslation('notifications');
  const [open, setOpen] = useState(false);
  const [hasOpened, setHasOpened] = useState(false);
  const inbox = useNotificationInbox(open);
  if (!inbox.authenticated) return null;

  const fallbackInboxLabel = (
    i18n.resolvedLanguage ?? i18n.language
  )?.startsWith('zh')
    ? '通知消息'
    : 'Notifications';

  const showInbox = () => {
    setHasOpened(true);
    setOpen(true);
  };
  const icon = (
    <Badge
      count={inbox.unread.data?.unread_count}
      size="small"
      style={{ color: 'inherit' }}
    >
      <BellOutlined />
    </Badge>
  );
  return (
    <>
      {dockLabel ? (
        <Button
          type="text"
          className="app-dock-item"
          aria-label={dockLabel}
          aria-expanded={open}
          onClick={showInbox}
          icon={icon}
        >
          {dockLabel}
        </Button>
      ) : (
        <Menu
          className="notification-bell-menu"
          mode="horizontal"
          selectedKeys={open ? ['notifications'] : []}
          disabledOverflow
          onClick={showInbox}
          items={[
            {
              key: 'notifications',
              label: (
                <span
                  className="notification-bell-menu__icon"
                  aria-label={t('inbox', { defaultValue: fallbackInboxLabel })}
                >
                  {icon}
                </span>
              )
            }
          ]}
        />
      )}
      {hasOpened ? (
        <Suspense fallback={null}>
          <NotificationInboxDrawer
            inbox={inbox}
            open={open}
            onClose={() => setOpen(false)}
            t={t}
          />
        </Suspense>
      ) : null}
    </>
  );
}
