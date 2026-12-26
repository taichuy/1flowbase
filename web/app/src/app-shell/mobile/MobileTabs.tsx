import { lazy, Suspense, useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { EmbeddedAgentAssistantPreview } from '../../features/agent-flow/components/embedded-assistant/EmbeddedAgentAssistantWindowHost';
import type { useNotificationInbox } from '../../features/notifications/hooks/use-notification-inbox';
import '../../features/notifications/components/notification-bell.css';
import { ensureApplicationNamespaces } from '../../shared/i18n/app-i18n';
import { LoadingState } from '../../shared/ui/loading-state/LoadingState';
import { useAssistantClientTools } from '../assistant-client-tools/context';
import { useMobilePage } from './navigation-context';

const Inbox = lazy(async () => {
  const [module] = await Promise.all([
    import('../../features/notifications/components/NotificationInboxDrawer'),
    ensureApplicationNamespaces(['notifications'])
  ]);
  return { default: module.NotificationInboxContent };
});

export function MobileTabPage({
  inbox
}: {
  inbox: ReturnType<typeof useNotificationInbox>;
}) {
  const { tab } = useMobilePage();
  const [visited, setVisited] = useState(false);
  useEffect(() => {
    if (tab === 'ai') setVisited(true);
  }, [tab]);
  const tools = useAssistantClientTools();
  const { back } = useMobilePage();
  const { t } = useTranslation('notifications');
  const { t: shell } = useTranslation('appShell');
  return (
    <Suspense fallback={<LoadingState compact />}>
      {(visited || tab === 'ai') && (
        <div className="mobile-chat-host" hidden={tab !== 'ai'}>
          <EmbeddedAgentAssistantPreview
            inline
            open={tab === 'ai'}
            pageKey="/me?tab=ai"
            clientTools={tools}
            onClose={back}
          />
        </div>
      )}
      {tab === 'inbox' && inbox.authenticated && (
        <section className="notification-inbox notification-inbox__body mobile-inbox-page">
          <h1>{shell('dock.inbox')}</h1>
          <Inbox inbox={inbox} t={t} handset />
        </section>
      )}
    </Suspense>
  );
}
