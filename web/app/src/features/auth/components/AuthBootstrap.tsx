import { discardDocumentScene } from './hero/document-motion';
import { type PropsWithChildren, useEffect } from 'react';

import { useAuthStore } from '../../../state/auth-store';
import { discardLoginEntryDiscovery } from '../api/login-entry-discovery';
import {
  type AuthSessionDiscovery,
  resetAuthSessionDiscovery,
  startAuthSessionDiscovery
} from '../api/auth-session-discovery';

function hydrate(discovery: AuthSessionDiscovery) {
  const store = useAuthStore.getState();
  if (discovery.status === 'authenticated') {
    discardDocumentScene();
    discardLoginEntryDiscovery();
    store.setAuthenticated(discovery.snapshot);
  } else if (discovery.status === 'anonymous') {
    store.setAnonymous();
  } else {
    discardDocumentScene();
    store.setBootstrapUnavailable();
  }
}

let retryFlight: Promise<void> | undefined;

export function retryAuthSession() {
  if (retryFlight) return retryFlight;
  if (!useAuthStore.getState().bootstrapUnavailable) return;
  resetAuthSessionDiscovery();
  retryFlight = startAuthSessionDiscovery()
    .then((result) => {
      // A completed sign-in or logout supersedes a pending probe.
      if (useAuthStore.getState().bootstrapUnavailable) hydrate(result);
    })
    .finally(() => {
      retryFlight = undefined;
    });
  return retryFlight;
}

export function AuthBootstrap({ children }: PropsWithChildren) {
  useEffect(() => {
    let cancelled = false;
    void startAuthSessionDiscovery().then((result) => {
      if (!cancelled && useAuthStore.getState().sessionStatus === 'unknown')
        hydrate(result);
    });
    window.addEventListener('online', retryAuthSession);
    return () => {
      cancelled = true;
      window.removeEventListener('online', retryAuthSession);
    };
  }, []);

  return <>{children}</>;
}
