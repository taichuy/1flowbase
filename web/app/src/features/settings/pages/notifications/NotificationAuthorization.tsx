import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState
} from 'react';
import { Alert, Button, QRCode, Space, Tag, Typography } from 'antd';
import CheckCircleOutlined from '@ant-design/icons/es/icons/CheckCircleOutlined';
import ClockCircleOutlined from '@ant-design/icons/es/icons/ClockCircleOutlined';
import CloseCircleOutlined from '@ant-design/icons/es/icons/CloseCircleOutlined';
import InfoCircleOutlined from '@ant-design/icons/es/icons/InfoCircleOutlined';
import MessageOutlined from '@ant-design/icons/es/icons/MessageOutlined';
import QrcodeOutlined from '@ant-design/icons/es/icons/QrcodeOutlined';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import { useTranslation } from 'react-i18next';
import type {
  NotificationAuthorizationDescriptor,
  NotificationAuthorizationOperation,
  NotificationAuthorizationView
} from '@1flowbase/api-client';
import { authorizeNotificationInstance } from '../../../notifications/api/queries';
import { NotificationDeliveryWindow } from './NotificationDeliveryWindow';
import { useAuthStore } from '../../../../state/auth-store';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';

type AuthorizationScope = {
  authorization: NotificationAuthorizationView;
  instance_id: string;
  actorId?: string;
  workspaceId?: string;
  csrfToken: string;
  canAuthorize: boolean;
};

type AuthorizationOwner = {
  scope: AuthorizationScope;
  request?: AbortController;
};

type AuthorizationCommandState = {
  scope: AuthorizationScope;
  view: NotificationAuthorizationView;
} & (
  | { phase: 'idle' | 'failed' }
  | { phase: 'busy'; operation: NotificationAuthorizationOperation['type'] }
);

export function NotificationAuthorization({
  instance_id,
  display_name,
  description,
  descriptor,
  authorization,
  beginOnMount = false,
  onChanged
}: {
  instance_id: string;
  display_name?: string;
  description?: string;
  descriptor: NotificationAuthorizationDescriptor;
  authorization: NotificationAuthorizationView;
  beginOnMount?: boolean;
  onChanged: () => void;
}) {
  const { t } = useTranslation('notifications');
  const csrfToken = useAuthStore((state) => state.csrfToken) ?? '';
  const actorId = useAuthStore((state) => state.actor?.id);
  const workspaceId = useAuthStore(
    (state) => state.actor?.current_workspace_id
  );
  const can = useConsoleOperationAccess();
  const canAuthorize = can('notifications.instances.authorization');
  const scope = useMemo<AuthorizationScope>(
    () => ({
      authorization,
      instance_id,
      actorId,
      workspaceId,
      csrfToken,
      canAuthorize
    }),
    [authorization, instance_id, actorId, workspaceId, csrfToken, canAuthorize]
  );
  const [commandState, setCommandState] = useState<AuthorizationCommandState>();
  // A replacement snapshot wins in render, before any effect can clean up.
  const local = commandState?.scope === scope ? commandState : undefined;
  const view = local?.view ?? authorization;
  const busy = local?.phase === 'busy' ? local.operation : undefined;
  const failed = local?.phase === 'failed';

  const ownerRef = useRef<AuthorizationOwner | null>(null);
  const changed = useRef(onChanged);
  useLayoutEffect(() => {
    changed.current = onChanged;
  }, [onChanged]);
  useLayoutEffect(() => {
    const owner: AuthorizationOwner = { scope };
    ownerRef.current = owner;
    return () => {
      // Revoke at commit, including unmount. Aborting never sends backend Cancel.
      ownerRef.current = null;
      owner.request?.abort();
    };
  }, [scope]);

  const command = useCallback(
    async (operation: NotificationAuthorizationOperation) => {
      const owner = ownerRef.current;
      if (owner?.scope !== scope || !scope.canAuthorize) return;
      const previous = owner.request;
      const controller = new AbortController();
      owner.request = controller;
      previous?.abort();
      const ownsRequest = () =>
        ownerRef.current === owner && owner.request === controller;
      setCommandState((current) => ({
        scope,
        view: current?.scope === scope ? current.view : scope.authorization,
        phase: 'busy',
        operation: operation.type
      }));
      let result: NotificationAuthorizationView;
      try {
        result = await authorizeNotificationInstance(
          scope.instance_id,
          operation,
          scope.csrfToken,
          controller.signal
        );
      } catch {
        if (!ownsRequest()) return;
        owner.request = undefined;
        setCommandState((current) => ({
          scope,
          view: current?.scope === scope ? current.view : scope.authorization,
          phase: 'failed'
        }));
        return;
      }
      if (!ownsRequest()) return;
      owner.request = undefined;
      setCommandState({ scope, view: result, phase: 'idle' });
      changed.current();
    },
    [scope]
  );

  const firstActionCode = descriptor.actions[0]?.code;
  const autoStarted = useRef(false);
  useEffect(() => {
    if (
      canAuthorize &&
      beginOnMount &&
      firstActionCode !== undefined &&
      !autoStarted.current
    ) {
      const timer = window.setTimeout(() => {
        if (ownerRef.current?.scope !== scope || autoStarted.current) return;
        autoStarted.current = true;
        void command({ type: 'begin', action: firstActionCode });
      }, 0);
      return () => window.clearTimeout(timer);
    }
  }, [canAuthorize, beginOnMount, firstActionCode, scope, command]);
  useEffect(() => {
    if (
      !canAuthorize ||
      view.status !== 'pending' ||
      !view.user_action ||
      failed ||
      busy
    )
      return;
    const timer = window.setTimeout(() => {
      const owner = ownerRef.current;
      if (owner?.scope !== scope || owner.request) return;
      void command({ type: 'poll' });
    }, view.user_action.poll_interval_seconds * 1000);
    return () => window.clearTimeout(timer);
  }, [canAuthorize, view, failed, busy, scope, command]);

  const statusLabel =
    view.status === 'authorized'
      ? t('authorization_authorized')
      : view.status === 'pending'
        ? t('authorization_pending')
        : view.status === 'invalid'
          ? t('authorization_invalid')
          : t('authorization_unauthorized');
  const authorized = view.status === 'authorized';
  const StatusIcon = authorized
    ? CheckCircleOutlined
    : view.status === 'invalid'
      ? CloseCircleOutlined
      : ClockCircleOutlined;
  return (
    <section
      className="notification-authorization"
      aria-label={t('channel_authorization')}
    >
      <div className="notification-authorization__heading">
        <h3>{t('channel_authorization')}</h3>
        <Tag
          className="notification-status"
          color={
            authorized
              ? 'success'
              : view.status === 'invalid'
                ? 'error'
                : view.status === 'pending'
                  ? 'warning'
                  : 'default'
          }
          icon={<StatusIcon />}
        >
          {statusLabel}
        </Tag>
        {view.status !== 'pending' && (
          <div className="notification-authorization__actions">
            {authorized && (
              <Button
                shape="round"
                icon={<ReloadOutlined />}
                disabled={!canAuthorize || !!busy}
                loading={busy === 'maintain'}
                onClick={() => void command({ type: 'maintain' })}
              >
                {t('delivery_window_refresh')}
              </Button>
            )}
            {descriptor.actions.map((action) => (
              <Button
                key={action.code}
                type={authorized ? 'text' : 'default'}
                shape="round"
                icon={
                  action.kind === 'qr_code' ? <QrcodeOutlined /> : undefined
                }
                disabled={!canAuthorize || !!busy}
                loading={busy === 'begin'}
                aria-label={
                  view.status === 'invalid' || authorized
                    ? t('authorization_reauthorize', { action: action.label })
                    : action.label
                }
                onClick={() =>
                  void command({ type: 'begin', action: action.code })
                }
              >
                {view.status === 'invalid' || authorized
                  ? t('reauthorize')
                  : action.label}
              </Button>
            ))}
          </div>
        )}
      </div>
      <div className="notification-authorization__panel">
        <div className="notification-authorization__summary">
          <div className="notification-authorization__icon">
            <MessageOutlined aria-hidden />
          </div>
          <div className="notification-authorization__identity">
            <h4>{display_name ?? t('authorization_status')}</h4>
            <p>
              {authorized
                ? t('authorization_ready')
                : (description ?? statusLabel)}
            </p>
          </div>
          <StatusIcon
            className={`notification-authorization__result${authorized ? ' notification-authorization__result--success' : view.status === 'invalid' ? ' notification-authorization__result--error' : ''}`}
            aria-hidden
          />
        </div>
        {view.delivery_window && (
          <NotificationDeliveryWindow delivery_window={view.delivery_window} />
        )}
        {view.status === 'pending' && view.user_action && (
          <div className="notification-authorization__qr">
            {view.user_action.kind === 'qr_code' ? (
              <>
                <QRCode value={view.user_action.uri} />
                <Typography.Text>{t('authorization_waiting')}</Typography.Text>
              </>
            ) : (
              <>
                {view.user_action.kind === 'user_code' && (
                  <Typography.Text code>
                    {view.user_action.code}
                  </Typography.Text>
                )}
                <Typography.Link
                  href={
                    view.user_action.kind === 'user_code'
                      ? view.user_action.verification_uri
                      : view.user_action.url
                  }
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  {view.user_action.kind === 'user_code'
                    ? t('authorization_verify_code')
                    : t('authorization_open_link')}
                </Typography.Link>
              </>
            )}
            <Typography.Text type="secondary">
              {t('authorization_not_delivery')}
            </Typography.Text>
            <Space wrap>
              <Button
                disabled={!canAuthorize}
                loading={busy === 'cancel'}
                onClick={() => void command({ type: 'cancel' })}
              >
                {t('authorization_cancel')}
              </Button>
              {failed && (
                <Button
                  disabled={!canAuthorize}
                  onClick={() => void command({ type: 'poll' })}
                >
                  {t('refresh')}
                </Button>
              )}
            </Space>
          </div>
        )}
      </div>
      {authorized && (
        <p className="notification-authorization__hint">
          <InfoCircleOutlined aria-hidden />
          <span>
            {view.delivery_window
              ? t('delivery_window_message_hint')
              : t('authorization_session_hint')}
          </span>
        </p>
      )}
      {failed && (
        <Alert type="error" showIcon title={t('authorization_failed')} />
      )}
    </section>
  );
}
