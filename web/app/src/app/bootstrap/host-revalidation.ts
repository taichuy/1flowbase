import type { QueryClient } from '@tanstack/react-query';
import type { ConsoleFrontstageBootstrapResponse } from '@1flowbase/api-client';
import { hostState, subscribeHost } from '../../shared/surface/host-control';
import { useAuthStore } from '../../state/auth-store';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../../state/navigation-query-scope';
import {
  pageActivation,
  type ActivePage
} from '../../features/frontstage/lib/runtime-cache/page-activation';
import { frontstagePageContentQueryKey } from '../../features/frontstage/api/page-content';
import {
  frontstagePageTreeQueryKey,
  getFrontstageApiBaseUrl
} from '../../features/frontstage/api/page-tree';
import { applyBootstrap } from './frontstage-startup-prefetch';
import {
  DEFAULT_BOOTSTRAP_VIEWPORT_CODE_LIMIT,
  fetchWithConditionalBootstrapCache,
  isBootstrapEndpointMarkedUnsupported,
  clearCachedBootstrapSnapshots
} from './early-console-startup-handoff';

export function startHostRevalidation(
  client: QueryClient,
  session: { verify: () => Promise<boolean>; networkChanged: () => void }
) {
  let page: ActivePage | undefined;
  let last = hostState()?.state;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending = false;
  let flight: AbortController | undefined;
  const visible = () =>
    last
      ? last.foreground && !last.settingsVisible
      : document.visibilityState === 'visible';
  function cancel() {
    clearTimeout(timer);
    flight?.abort();
    flight = undefined;
  }
  function schedule(force = false) {
    pending ||= force;
    if (!visible() || flight) return;
    clearTimeout(timer);
    timer = setTimeout(() => void run(), 200);
  }
  async function run() {
    if (!visible() || flight) return;
    const target = page;
    const auth = useAuthStore.getState();
    const actor = auth.actor,
      workspaceId = actor?.current_workspace_id;
    if (!actor || !workspaceId) return;
    const scope = selectNavigationQueryScope(auth);
    const force = pending;
    pending = false;
    if (!force) {
      if (!target) return;
      const content = client.getQueryState(
        frontstagePageContentQueryKey(
          workspaceId,
          target.pageId,
          target.tabRef ?? target.tabId
        )
      );
      if (
        !content?.data ||
        Date.now() - content.dataUpdatedAt < navigationQueryStaleTime
      )
        return;
    }
    const request = new AbortController();
    flight = request;
    const current = () =>
      !request.signal.aborted &&
      useAuthStore.getState().actor === actor &&
      selectNavigationQueryScope(useAuthStore.getState()) === scope;
    const role = actor.effective_display_role ?? '';
    const baseUrl = getFrontstageApiBaseUrl();
    try {
      if (force && !(await session.verify())) return;
      if (!current() || !target) return;
      const { slug, pageId, tabRef, tabId } = target;
      const key = frontstagePageContentQueryKey(
        workspaceId,
        pageId,
        tabRef ?? tabId
      );
      const before = client.getQueryState(key)?.dataUpdatedAt;
      const writable = () =>
        current() &&
        !target.isProtected() &&
        client.getQueryState(key)?.dataUpdatedAt === before;
      let unchanged = false;
      const payload =
        await fetchWithConditionalBootstrapCache<ConsoleFrontstageBootstrapResponse>(
          {
            actorId: actor.id,
            workspaceId,
            role,
            scope,
            locale: auth.me?.preferred_locale ?? 'default',
            baseUrl,
            query: {
              slug,
              page_id: pageId,
              tab_reference: tabRef,
              code_limit: DEFAULT_BOOTSTRAP_VIEWPORT_CODE_LIMIT
            },
            signal: request.signal,
            onNotModified: () => {
              unchanged = true;
            },
            shouldPersist: writable
          }
        );
      if (!current() || !Array.isArray(payload?.pages)) return;
      if (
        payload.resolved_page_id !== pageId ||
        !payload.page_detail ||
        !payload.block_roots ||
        !payload.resolved_tab_id ||
        (payload.block_roots.length > 0 && payload.block_codes === null)
      ) {
        clearCachedBootstrapSnapshots();
        client.setQueryData(
          frontstagePageTreeQueryKey(workspaceId, scope),
          payload.pages
        );
        target.denied();
        return;
      }
      if (unchanged) {
        // Touch freshness only; do not reseed or recreate any page instances.
        if (writable()) {
          client.setQueryData(key, (old) => old);
          target.applied();
        }
        return;
      }
      if (!writable()) {
        target.changed();
        return;
      }
      applyBootstrap(client, payload, workspaceId, actor.id, scope, {
        kind: 'slug',
        slug,
        pageId,
        tabRef
      });
      target.applied();
    } catch (error) {
      if (!current()) return;
      const status = (error as { status?: number })?.status;
      if (status === 401) await session.verify();
      else if (status === 403 && target) {
        clearCachedBootstrapSnapshots();
        target.denied();
      } else if (
        target &&
        isBootstrapEndpointMarkedUnsupported(baseUrl, role)
      ) {
        if (target.isProtected()) target.changed();
        else await target.fallback().catch(() => {});
      }
      // Transient read failures retain the authorized view until the next event.
    } finally {
      if (flight === request) {
        flight = undefined;
        pending = false;
      }
    }
  }
  function network() {
    session.networkChanged();
    cancel();
    schedule(true);
  }
  const unsubscribe = subscribeHost(({ state }) => {
    const prior = last;
    last = state;
    if (!prior) return;
    const switched = prior.network.networkSeq !== state.network.networkSeq;
    const resumed =
      prior.resumeSeq !== state.resumeSeq ||
      (!prior.foreground && state.foreground);
    if (!visible()) {
      cancel();
      pending = true;
      return;
    }
    if (switched) {
      if (state.network.online === false && !resumed) {
        session.networkChanged();
        cancel();
        pending = true;
        return;
      }
      network();
      return;
    }
    if (resumed || pending) schedule(true);
  });
  const visibility = () => {
    if (!last) {
      if (visible()) schedule(true);
      else cancel();
    }
  };
  const online = () => {
    if (!last) network();
  };
  document.addEventListener('visibilitychange', visibility);
  window.addEventListener('online', online);
  pageActivation.set(client, {
    activate(target) {
      if (flight && !page) {
        cancel();
        pending = true;
      }
      page = target;
      schedule();
      return () => {
        if (page === target) {
          page = undefined;
          cancel();
          if (pending) schedule(true);
        }
      };
    },
    refresh() {
      if (!page) return false;
      schedule(true);
      return true;
    }
  });
  return () => {
    cancel();
    unsubscribe();
    pageActivation.delete(client);
    document.removeEventListener('visibilitychange', visibility);
    window.removeEventListener('online', online);
  };
}
