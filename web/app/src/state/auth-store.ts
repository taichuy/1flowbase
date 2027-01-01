import { create } from 'zustand';

import type {
  ConsoleAvailableRole,
  ConsoleMe,
  ConsoleSessionActor
} from '@1flowbase/api-client/auth';

export interface AuthSnapshot {
  csrfToken: string;
  actor: ConsoleSessionActor;
  me: ConsoleMe | null;
  availableRoles?: ConsoleAvailableRole[];
}

interface AuthState {
  sessionStatus: 'unknown' | 'authenticated' | 'anonymous';
  bootstrapUnavailable: boolean;
  setBootstrapUnavailable: () => void;
  csrfToken: string | null;
  actor: ConsoleSessionActor | null;
  me: ConsoleMe | null;
  availableRoles: ConsoleAvailableRole[];
  setAuthenticated: (payload: AuthSnapshot) => void;
  setAnonymous: (notice?: 'signed_out') => void;
  sessionNotice: 'expired' | 'signed_out' | null;
  dismissSessionNotice: () => void;
  expired: {
    actorId: string;
    workspaceId?: string | null;
    path: string;
  } | null;
  expireSession: () => void;
  setMe: (me: ConsoleMe) => void;
}

const initialState = {
  sessionNotice: null,
  expired: null,
  sessionStatus: 'unknown' as const,
  bootstrapUnavailable: false,
  csrfToken: null,
  actor: null,
  me: null,
  availableRoles: []
};

export const useAuthStore = create<AuthState>((set) => ({
  ...initialState,
  setAuthenticated: ({ csrfToken, actor, me, availableRoles }) =>
    set({
      sessionNotice: null,
      expired: null,
      sessionStatus: 'authenticated',
      bootstrapUnavailable: false,
      csrfToken,
      actor,
      me,
      availableRoles: availableRoles ?? []
    }),
  expireSession: () =>
    set(({ actor }) => ({
      ...initialState,
      sessionStatus: 'anonymous',
      sessionNotice: actor ? 'expired' : null,
      expired: actor
        ? {
            actorId: actor.id,
            workspaceId: actor.current_workspace_id,
            path: window.location.pathname + window.location.search
          }
        : null
    })),
  setBootstrapUnavailable: () =>
    set({
      ...initialState,
      sessionStatus: 'anonymous',
      bootstrapUnavailable: true
    }),
  setAnonymous: (notice) =>
    set({
      ...initialState,
      sessionStatus: 'anonymous',
      sessionNotice: notice ?? null
    }),
  dismissSessionNotice: () => set({ sessionNotice: null }),
  setMe: (me) =>
    set((state) => ({
      me,
      sessionStatus: state.actor ? 'authenticated' : state.sessionStatus
    }))
}));

export function resetAuthStore() {
  useAuthStore.setState(initialState);
}
