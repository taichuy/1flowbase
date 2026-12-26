import { discardDocumentScene } from './hero/document-motion';
import { type PropsWithChildren, useEffect, useState } from 'react';

import { useAuthStore } from '../../../state/auth-store';
import { discardLoginEntryDiscovery } from '../api/login-entry-discovery';
import { mobile } from '../../../shared/surface/mobile-bridge';
import { authText } from '../lib/auth-i18n';
import {
  resetAuthSessionDiscovery,
  startAuthSessionDiscovery
} from '../api/auth-session-discovery';

export function AuthBootstrap({ children }: PropsWithChildren) {
  const [unavailable, setUnavailable] = useState(false);
  const setAuthenticated = useAuthStore((state) => state.setAuthenticated);
  const setAnonymous = useAuthStore((state) => state.setAnonymous);

  useEffect(() => {
    let cancelled = false;

    let retrying = false;
    let failed = false;
    const retry = () => {
      if (!failed || retrying) return;
      retrying = true;
      resetAuthSessionDiscovery();
      void bootstrap();
    };
    const bootstrap = async () => {
      const discovery = await startAuthSessionDiscovery();
      if (cancelled || useAuthStore.getState().sessionStatus !== 'unknown') {
        return;
      }
      retrying = false;
      failed = discovery.status === 'unavailable';
      setUnavailable(failed);
      if (failed) {
        discardDocumentScene();
        return;
      }
      if (discovery.status === 'authenticated') {
        discardDocumentScene();
        discardLoginEntryDiscovery();
        setAuthenticated(discovery.snapshot);
      } else {
        setAnonymous();
      }
    };

    window.addEventListener('online', retry);
    void bootstrap();

    return () => {
      window.removeEventListener('online', retry);
      cancelled = true;
    };
  }, [setAuthenticated, setAnonymous]);

  if (unavailable)
    return (
      <div className="application-bootstrap-failure" role="alert">
        <strong>{authText('sign_in.unavailable')}</strong>
        <button type="button" onClick={() => location.reload()}>
          {authText('sign_in.reconnect')}
        </button>
        {mobile.supports('settings.open') && (
          <button
            type="button"
            onClick={() => void mobile.settings.open().catch(() => undefined)}
          >
            {authText('sign_in.server')}
          </button>
        )}
      </div>
    );
  return <>{children}</>;
}
