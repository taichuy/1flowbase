import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import {
  FALLBACK_APP_LOCALE,
  toAppLocale
} from '../../../../shared/i18n/locales';
import { useState } from 'react';
import {
  CONSOLE_POLICY_TAB,
  PLUGIN_POLICY_TAB,
  OTHER_POLICY_TAB,
  DYNAMIC_ROUTE_TAB,
  type RolePermissionTab
} from './role-permission-tabs';
import {
  fetchSettingsRoles,
  settingsRolesQueryKey,
  fetchSettingsRoleConsolePolicy,
  fetchSettingsRoleFrontstageRoutes,
  settingsRoleConsolePolicyQueryKey,
  settingsRoleFrontstageRoutesQueryKey
} from '../../api/identity-access/roles';
import {
  fetchSettingsConsolePolicyCatalog,
  settingsConsolePolicyCatalogQueryKey
} from '../../api/identity-access/permissions';

// Mounted by the authorized section outside Suspense, alongside the lazy panel import.
export function useRoleDirectory(activePermissionTab: RolePermissionTab) {
  const { i18n } = useTranslation();
  const consolePolicyCatalogLocale =
    toAppLocale(i18n.resolvedLanguage) ??
    toAppLocale(i18n.language) ??
    FALLBACK_APP_LOCALE;
  const rolesQuery = useQuery({
    queryKey: settingsRolesQueryKey,
    queryFn: fetchSettingsRoles
  });
  const consolePolicyCatalogQuery = useQuery({
    queryKey: settingsConsolePolicyCatalogQueryKey(consolePolicyCatalogLocale),
    queryFn: () => fetchSettingsConsolePolicyCatalog(consolePolicyCatalogLocale)
  });
  const [requestedRoleCode, setSelectedRoleCode] = useState<string | null>(
    null
  );
  const selectedRole =
    rolesQuery.data?.find((r) => r.code === requestedRoleCode) ??
    rolesQuery.data?.[0] ??
    null;
  const selectedRoleCode = selectedRole?.code ?? null;

  const [isCreateModalOpen, setIsCreateModalOpen] = useState(false);
  const needsRoutes = activePermissionTab === DYNAMIC_ROUTE_TAB;
  const needsPolicy =
    activePermissionTab === CONSOLE_POLICY_TAB ||
    activePermissionTab === PLUGIN_POLICY_TAB ||
    activePermissionTab === OTHER_POLICY_TAB;
  const roleFrontstageRoutesQuery = useQuery({
    queryKey: settingsRoleFrontstageRoutesQueryKey(selectedRoleCode ?? 'none'),
    queryFn: () => fetchSettingsRoleFrontstageRoutes(selectedRoleCode ?? ''),
    enabled: needsRoutes && Boolean(selectedRoleCode)
  });

  const roleConsolePolicyQuery = useQuery({
    queryKey: settingsRoleConsolePolicyQueryKey(selectedRoleCode ?? 'none'),
    queryFn: () => fetchSettingsRoleConsolePolicy(selectedRoleCode ?? ''),
    enabled: needsPolicy && Boolean(selectedRoleCode)
  });

  return {
    rolesQuery,
    consolePolicyCatalogQuery,
    consolePolicyCatalogLocale,
    selectedRole,
    selectedRoleCode,
    setSelectedRoleCode,
    isCreateModalOpen,
    setIsCreateModalOpen,
    roleFrontstageRoutesQuery,
    roleConsolePolicyQuery,
    activeRoleQuery: needsRoutes
      ? roleFrontstageRoutesQuery
      : needsPolicy
        ? roleConsolePolicyQuery
        : null
  };
}
