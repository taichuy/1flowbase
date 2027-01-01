import { lazy, Suspense, useEffect } from 'react';
import { useAuthStore } from '../state/auth-store';
import { SignInPage } from '../features/auth/pages/SignInPage';
import { AnonymousLoadingState } from '../features/auth/components/anonymous-loading/AnonymousLoadingState';
import { discardDocumentScene } from '../features/auth/components/hero/document-motion';
import {
  navigatePublicRoute,
  usePublicLocation
} from '../features/auth/lib/anonymous-navigation';

const McpAuthRuntime = lazy(() =>
  import('../features/auth/components/public-runtime/McpAuthRuntime').then(
    (module) => ({ default: module.McpAuthRuntime })
  )
);

export function PublicRouterProvider() {
  const bootstrapUnavailable = useAuthStore((s) => s.bootstrapUnavailable);
  const location = usePublicLocation();
  const url = new URL(location, window.location.origin);
  const signIn = /^\/sign-in\/?$/.test(url.pathname);
  const mcp = /^\/mcp\/authorize\/?$/.test(url.pathname);
  const loginEntryId = url.searchParams.get('login_entry_id') ?? undefined;
  const inviteToken = url.searchParams.get('invite') ?? undefined;
  const requestId = url.searchParams.get('request_id') ?? undefined;
  useEffect(() => {
    if (mcp) discardDocumentScene();
    else if (
      !signIn &&
      !bootstrapUnavailable &&
      useAuthStore.getState().sessionStatus !== 'authenticated'
    )
      navigatePublicRoute({ to: '/sign-in', replace: true });
  }, [mcp, signIn, bootstrapUnavailable]);
  if (mcp)
    return (
      <Suspense fallback={<AnonymousLoadingState fullscreen />}>
        <McpAuthRuntime requestId={requestId} />
      </Suspense>
    );
  return (
    <SignInPage
      loginEntryId={signIn && loginEntryId?.trim() ? loginEntryId : undefined}
      inviteToken={inviteToken?.trim() ? inviteToken.trim() : undefined}
    />
  );
}
