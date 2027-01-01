import {
  type ReactNode,
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState
} from 'react';
import { externalAuthErrorText, useAuthTranslation } from '../lib/auth-i18n';

import {
  navigatePublicRoute,
  usePublicLocation
} from '../lib/anonymous-navigation';

import { AnonymousLoadingState as LoadingState } from '../components/anonymous-loading/AnonymousLoadingState';
import { AUTH_ERROR_ICON_PATH } from '../components/anonymous-loading/AnonymousLoadingView';
import { useAuthStore } from '../../../state/auth-store';
import { retryAuthSession } from '../components/AuthBootstrap';
import { prepareConsoleStartup } from '../api/auth-session-discovery';
import {
  fetchCurrentMe,
  fetchCurrentSession,
  type PublicLoginEntry
} from '../api/session';
// Only an existing session can expire or sign out after startup.
const SessionNotice = lazy(() =>
  import('./SessionNotice').then((module) => ({ default: module.SessionNotice }))
);

const BuiltinPasswordSignIn = lazy(() =>
  import('../components/BuiltinPasswordSignIn').then((module) => ({
    default: module.BuiltinPasswordSignIn
  }))
);

import { useLoginEntrySelection } from '../hooks/use-login-entry-selection';
import { SignInPanel } from '../components/hero/SignInPanel';
import { HeroAnimation } from '../components/HeroAnimation';

import { DefaultPasswordSignIn } from '../components/default-password/DefaultPasswordSignIn';
import { matchesDefaultPasswordSource } from '../components/default-password/source-identity';
import {
  pauseAuthenticatedPrewarm,
  useAuthenticatedPrewarm
} from '../lib/authenticated-prewarm';

const CustomAuthRuntime = lazy(() =>
  import('../components/public-runtime/CustomAuthRuntime').then((module) => ({
    default: module.CustomAuthRuntime
  }))
);

import { prefetchPublicAuthEntry } from '../lib/public-auth-loading';
import { redirectToExternalLogin } from '../lib/external-login';
import './sign-in-page.css';
import { usePublicSystemMetadata } from '../lib/public-system-metadata';

interface SignInPageProps {
  loginEntryId?: string;
  inviteToken?: string;
}

export function SignInPage({ loginEntryId, inviteToken }: SignInPageProps) {
  const { data: metadata } = usePublicSystemMetadata();
  const navigate = navigatePublicRoute;
  const location = usePublicLocation();
  const { t, locale } = useAuthTranslation();
  const locationUrl = new URL(location, window.location.origin);
  const externalError = locationUrl.searchParams.get('auth_error');
  const urlInviteToken =
    inviteToken?.trim() ||
    locationUrl.searchParams.get('invite')?.trim() ||
    undefined;
  const notice = useAuthStore((s) => s.sessionNotice);
  const bootstrapUnavailable = useAuthStore((s) => s.bootstrapUnavailable);
  const inPlace =
    bootstrapUnavailable && !/^\/sign-in\/?$/.test(locationUrl.pathname);
  const [localEntryId, setLocalEntryId] = useState<string>();
  const [retrying, setRetrying] = useState(false);
  const setAuthenticated = useAuthStore((state) => state.setAuthenticated);
  const [startingEntryId, setStartingEntryId] = useState<string | null>(null);
  const [startFailed, setStartFailed] = useState(false);
  const startingRef = useRef(false);
  const isStarting = startingEntryId !== null;
  const effectiveInviteToken = urlInviteToken || undefined;

  useEffect(() => {
    const reset = () => {
      startingRef.current = false;
      setStartingEntryId(null);
    };
    window.addEventListener('pageshow', reset);
    return () => window.removeEventListener('pageshow', reset);
  }, []);

  const activateLoginEntry = useCallback(
    (entry: PublicLoginEntry) => {
      if (startingRef.current) return;
      if (entry.entry_action === 'external_login') {
        startingRef.current = true;
        setStartingEntryId(entry.id);
        setStartFailed(false);
        try {
          if (effectiveInviteToken) {
            redirectToExternalLogin(entry.id, undefined, effectiveInviteToken);
          } else {
            redirectToExternalLogin(entry.id);
          }
        } catch {
          startingRef.current = false;
          setStartingEntryId(null);
          setStartFailed(true);
        }
      } else if (inPlace) {
        setLocalEntryId(entry.id);
      } else {
        void navigate({ to: '/sign-in', search: { login_entry_id: entry.id } });
      }
    },
    [effectiveInviteToken, inPlace, navigate]
  );
  const {
    loginEntries,
    loading,
    discoveryFailed,
    retry,
    selectedLoginEntry,
    effectiveLoginEntry
  } = useLoginEntrySelection(
    inPlace ? localEntryId : loginEntryId,
    Boolean(effectiveInviteToken)
  );
  const errorEntries =
    effectiveLoginEntry?.entry_action === 'external_login'
      ? [effectiveLoginEntry]
      : loginEntries;
  const choices =
    effectiveLoginEntry?.entry_action === 'external_login'
      ? [effectiveLoginEntry]
      : !effectiveLoginEntry && loginEntries.length > 1
        ? loginEntries
        : [];
  const isDefaultPassword = useMemo(
    () =>
      Boolean(
        effectiveLoginEntry &&
        matchesDefaultPasswordSource(effectiveLoginEntry.public_ui_block)
      ),
    [effectiveLoginEntry]
  );

  const formHost = useRef<HTMLDivElement>(null);
  useAuthenticatedPrewarm(formHost, effectiveLoginEntry);
  // Each selected entry owns its own authentication callbacks.
  const authOwner = useMemo(
    () => ({ active: false, selectedLoginEntry }),
    [selectedLoginEntry]
  );
  useEffect(() => {
    authOwner.active = true;
    return () => {
      authOwner.active = false;
    };
  }, [authOwner]);

  const requestLoginEntrySelector = useCallback(() => {
    if (inPlace) return setLocalEntryId(undefined);
    void navigate({
      to: '/sign-in',
      search: { login_entry_id: undefined },
      replace: true
    });
  }, [inPlace, navigate]);

  const loginEntrySelector = useMemo(
    () =>
      loginEntries.length > 1 ? { request: requestLoginEntrySelector } : null,
    [loginEntries.length, requestLoginEntrySelector]
  );

  useEffect(() => {
    if (loading || discoveryFailed || !loginEntryId) return;
    const pointsToEnabledLoginEntry =
      loginEntries.length > 1 &&
      loginEntries.some((instance) => instance.id === loginEntryId);
    if (!pointsToEnabledLoginEntry) requestLoginEntrySelector();
  }, [
    loginEntryId,
    discoveryFailed,
    loading,
    loginEntries,
    requestLoginEntrySelector
  ]);

  const handleAuthenticated = useCallback(
    async (_session: {
      csrf_token: string;
      effective_display_role: string;
      current_workspace_id: string;
    }) => {
      if (!authOwner.active) return;
      pauseAuthenticatedPrewarm();
      const [me, currentSession] = await Promise.all([
        fetchCurrentMe(),
        fetchCurrentSession()
      ]);
      // Commit only to the entry that initiated these reads.
      if (authOwner.active) {
        const snapshot = {
          csrfToken: currentSession.csrf_token,
          actor: currentSession.actor,
          me,
          availableRoles: currentSession.available_roles
        };
        const previous = useAuthStore.getState().expired;
        const { pathname, search, hash } = window.location;
        const keepPath =
          /^\/(?![/\\])/.test(pathname) &&
          !/^\/(?:sign-in|mcp\/authorize)\/?$/.test(pathname);
        const target = keepPath
          ? pathname + search + hash
          : previous &&
              previous.actorId === snapshot.actor.id &&
              previous.workspaceId === snapshot.actor.current_workspace_id &&
              /^\/(?![/\\])/.test(previous.path)
            ? previous.path
            : '/';
        prepareConsoleStartup(snapshot, target);
        if (!keepPath && target !== '/')
          window.history.replaceState(null, '', target);
        setAuthenticated(snapshot);
        if (!keepPath && target === '/') navigate({ to: '/' });
      }
    },
    [authOwner, navigate, setAuthenticated]
  );

  useEffect(() => {
    const nextTitle =
      metadata?.page_title?.trim() || metadata?.system_name?.trim();
    if (nextTitle && document.title !== nextTitle) {
      document.title = nextTitle;
    }
  }, [metadata?.page_title, metadata?.system_name]);

  return (
    <div className="auth-sign-in-page">
      {notice && (
        <Suspense fallback={null}>
          <SessionNotice />
        </Suspense>
      )}
      <HeroAnimation
        hide_login_tagline={metadata?.hide_login_tagline !== false}
        login_hero_title={metadata?.login_hero_title}
        login_hero_tagline={metadata?.login_hero_tagline}
      />
      <div ref={formHost} style={{ display: 'contents' }}>
        <SignInPanel
          inert={isStarting}
          footer={t('sign_in.footer')}
          hideFooter={
            metadata === undefined || Boolean(metadata.hide_powered_by)
          }
          filing_html={metadata?.filing_html}
        >
          {urlInviteToken ? (
            <output
              className="auth-sign-in-invite-banner"
              data-testid="sign-in-invitation-banner"
            >
              {t('sign_in.invitation_detected')}
            </output>
          ) : null}
          {bootstrapUnavailable && (
            <AuthError>
              {t('sign_in.unavailable')}{' '}
              <button
                type="button"
                disabled={retrying || (loading && discoveryFailed)}
                onClick={async () => {
                  setRetrying(true);
                  if (discoveryFailed) retry();
                  await retryAuthSession();
                  setRetrying(false);
                }}
              >
                {t('sign_in.reconnect')}
              </button>
            </AuthError>
          )}
          {externalError ? (
            <AuthError>
              {externalAuthErrorText(externalError, errorEntries, locale)}
            </AuthError>
          ) : null}
          {startFailed ? (
            <AuthError>
              {externalAuthErrorText('failed', errorEntries, locale)}
            </AuthError>
          ) : null}
          {loading ? <LoadingState compact /> : null}
          {!loading && choices.length > 0 ? (
            <div className="auth-sign-in-selector">
              {effectiveLoginEntry && loginEntrySelector ? (
                <button
                  className="auth-sign-in-selector-button"
                  type="button"
                  disabled={isStarting}
                  onClick={requestLoginEntrySelector}
                >
                  {t('external_auth.other_methods')}
                </button>
              ) : null}
              {choices.map((instance) => {
                const prefetch =
                  instance.entry_action === 'render_ui'
                    ? () => prefetchPublicAuthEntry(instance.public_ui_block)
                    : undefined;
                return (
                  <button
                    key={instance.id}
                    className="auth-sign-in-selector-button"
                    type="button"
                    disabled={isStarting}
                    aria-busy={startingEntryId === instance.id}
                    onPointerEnter={prefetch}
                    onFocus={prefetch}
                    onClick={() => activateLoginEntry(instance)}
                  >
                    {instance.title}
                  </button>
                );
              })}
            </div>
          ) : null}
          {!loading &&
          effectiveLoginEntry?.entry_action === 'render_ui' &&
          isDefaultPassword ? (
            <DefaultPasswordSignIn
              key={effectiveLoginEntry.id}
              instance={effectiveLoginEntry}
              loginEntrySelector={loginEntrySelector}
              onAuthenticated={handleAuthenticated}
              invitationToken={effectiveInviteToken}
            />
          ) : null}
          {!loading &&
          effectiveLoginEntry?.entry_action === 'render_ui' &&
          !isDefaultPassword ? (
            <Suspense fallback={<LoadingState compact />}>
              <CustomAuthRuntime
                key={effectiveLoginEntry.id}
                instance={effectiveLoginEntry}
                loginEntrySelector={loginEntrySelector}
                onAuthenticated={handleAuthenticated}
                invitationToken={effectiveInviteToken}
              />
            </Suspense>
          ) : null}
          {!loading && (discoveryFailed || loginEntries.length === 0) ? (
            <Suspense fallback={<LoadingState compact />}>
              <BuiltinPasswordSignIn
                onAuthenticated={handleAuthenticated}
                invitationToken={effectiveInviteToken}
              />
            </Suspense>
          ) : null}
        </SignInPanel>
      </div>
      {isStarting ? (
        <LoadingState fullscreen className="auth-sign-in-loading-overlay" />
      ) : null}
    </div>
  );
}

function AuthError({ children }: { children: ReactNode }) {
  return (
    <div className="auth-sign-in-error" role="alert">
      <svg
        aria-hidden="true"
        viewBox="64 64 896 896"
        fill="currentColor"
        fillRule="evenodd"
      >
        <path d={AUTH_ERROR_ICON_PATH} />
      </svg>
      <span>{children}</span>
    </div>
  );
}
