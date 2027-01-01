import { useEffect, useMemo, useState } from 'react';
import { consumeLoginEntryDiscovery } from '../api/login-entry-discovery';
import type { PublicLoginEntry, PublicOnboardingMode } from '../api/session';

export function useLoginEntrySelection(
  loginEntryId: string | undefined,
  hasInviteToken: boolean
) {
  const [loginEntries, setLoginEntries] = useState<PublicLoginEntry[]>([]);
  const [onboardingMode, setOnboardingMode] = useState<
    PublicOnboardingMode | undefined
  >(undefined);
  const [attempt, setAttempt] = useState(0);
  const [loading, setLoading] = useState(true);
  const [discoveryFailed, setDiscoveryFailed] = useState(false);

  const selectedLoginEntry = useMemo(
    () =>
      loginEntries.length === 1
        ? loginEntries[0]
        : (loginEntries.find((item) => item.id === loginEntryId) ?? null),
    [loginEntryId, loginEntries]
  );
  const effectiveLoginEntry = useMemo(() => {
    if (!selectedLoginEntry) return null;
    if (
      (hasInviteToken ||
        onboardingMode === 'personal_workspace' ||
        onboardingMode === 'default_workspace') &&
      selectedLoginEntry.auth_type === 'password-local' &&
      selectedLoginEntry.public_variables.self_registration_enabled !== true
    ) {
      return {
        ...selectedLoginEntry,
        public_variables: {
          ...selectedLoginEntry.public_variables,
          self_registration_enabled: true
        }
      };
    }
    return selectedLoginEntry;
  }, [hasInviteToken, onboardingMode, selectedLoginEntry]);
  useEffect(() => {
    let active = true;
    consumeLoginEntryDiscovery()
      .then((payload) => {
        if (!active) return;
        setLoginEntries(payload.login_entries);
        setOnboardingMode(payload.onboarding_mode);
        setDiscoveryFailed(false);
      })
      .catch(() => {
        if (!active) return;
        setLoginEntries([]);
        setOnboardingMode(undefined);
        setDiscoveryFailed(true);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [attempt]);

  return {
    retry: () => {
      setLoading(true);
      setAttempt((value) => value + 1);
    },
    loginEntries,
    loading,
    discoveryFailed,
    selectedLoginEntry,
    effectiveLoginEntry
  };
}
