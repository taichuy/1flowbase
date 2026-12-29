import { useEffect, useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import {
  fetchConsolePluginSettingsModuleAsset,
  grantConsolePluginSettingsOrigin,
  type ConsolePluginSettingsPage
} from '@1flowbase/api-client';
import { createFetchedNativeReactModuleRegistry } from '../../../../shared/code-block/fetched-modules/registry';
import type { NativeTrustedBlockPreparePlan } from '@1flowbase/page-runtime/browser';
import { Alert, Button, Flex, Modal } from 'antd';
import LoadingOutlined from '@ant-design/icons/es/icons/LoadingOutlined';
import { useTranslation } from 'react-i18next';

import {
  prepareNativeReactSource,
  type NativeReactSourcePreparationResult
} from '../../../../shared/code-block/native-react-source-preparation';
import { resolveAppLocale } from '../../../../shared/i18n/locales';
import { useAuthStore } from '../../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../../state/navigation-query-scope';
import {
  FrontstageNativeTrustedBlockPortalHost,
  type FrontstageNativeTrustedBlockReactComponent
} from '../../../frontstage/lib/native-adapter/native-trusted-block-react-adapter';
import { createFrontstageUnavailableBlockContext } from '../../../frontstage/lib/native-trusted-block/unavailable-context';
import { evaluateFrontstageReactArtifact } from '../../../frontstage/lib/native-modules/modal/evaluator';
import { createFrontstageNativeReactModuleRegistry } from '../../../frontstage/lib/native-modules/registry';
import { pluginSettingsPageQueryOptions } from '../../api/ui-management';
import { SettingsSectionSurface } from '../../components/SettingsSectionSurface';

function pageRenderEpoch(page: ConsolePluginSettingsPage) {
  return `${page.route_id}:${page.template_id}:${page.applied_plugin_version}:${page.revision}`;
}

type PreparedPage = Extract<NativeReactSourcePreparationResult, { ok: true }>;
const preparedPages = new Map<string, PreparedPage>();
const preparedPageLimit = 16;

function preparationKey(page: ConsolePluginSettingsPage, scope: string) {
  // The module manifest includes content digests and the declarations used to compile.
  return JSON.stringify([
    scope,
    pageRenderEpoch(page),
    page.source,
    page.code_modules
  ]);
}

function rememberPreparedPage(key: string, prepared: PreparedPage) {
  preparedPages.delete(key);
  preparedPages.set(key, prepared);
  if (preparedPages.size > preparedPageLimit) {
    const oldest = preparedPages.keys().next();
    if (!oldest.done) preparedPages.delete(oldest.value);
  }
}

function PluginPageLoading() {
  const { t } = useTranslation('settings');
  return (
    <Flex role="status" align="center" justify="center" gap="small">
      <LoadingOutlined spin aria-hidden="true" />
      {t('extension_market.loading_settings')}
    </Flex>
  );
}

function PluginPageFailure({ retry }: { retry: () => void }) {
  const { t } = useTranslation('settings');
  return (
    <Alert
      type="error"
      showIcon
      title={t('auto.plugin_settings_page_failed')}
      action={
        <Button size="small" onClick={retry}>
          {t('extension_market.reload_settings')}
        </Button>
      }
    />
  );
}

function RestrictedPluginSettingsPage({
  page,
  retry
}: {
  page: ConsolePluginSettingsPage;
  retry: () => void;
}) {
  const { t } = useTranslation('settings');
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const [reviewing, setReviewing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const target = page.render_mode === 'restricted' ? page.origin_grant : null;
  const approve = async () => {
    if (!target || !csrfToken || saving) return;
    setSaving(true);
    setFailed(false);
    try {
      await grantConsolePluginSettingsOrigin(target, page.feature_id, csrfToken);
      // The grant response is not a render decision. Re-read the scoped page.
      retry();
    } catch {
      setFailed(true);
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      <Alert
        type="warning"
        showIcon
        title={t('extension_market.origin_blocked')}
        description={t('extension_market.origin_required')}
        action={
          <Flex gap="small">
            {target && csrfToken && (
              <Button onClick={() => setReviewing(true)}>
                {t('extension_market.origin_review')}
              </Button>
            )}
            <Button onClick={retry}>{t('extension_market.reload_settings')}</Button>
          </Flex>
        }
      />
      {target && csrfToken && (
        <Modal
          open={reviewing}
          title={t('extension_market.origin_review')}
          okText={t('extension_market.origin_allow')}
          okButtonProps={{ danger: true }}
          confirmLoading={saving}
          onCancel={() => setReviewing(false)}
          onOk={approve}
        >
          <p>{page.provider_code} · {page.applied_plugin_version} · {page.feature_id}</p>
          <p>{target.resource_scope === 'system'
            ? t('extension_market.origin_system')
            : t('extension_market.origin_workspace')}</p>
          <p>{t('extension_market.origin_warning')}</p>
          {failed && <Alert type="error" title={t('extension_market.origin_failed')} />}
        </Modal>
      )}
    </>
  );
}

export function PluginSettingsPage({ route_id }: { route_id: string }) {
  const [retrying, setRetrying] = useState(false);
  const scope = useAuthStore(selectNavigationQueryScope);
  // A compiled artifact can be reused; a prior mount's authorization cannot.
  const query = useQuery({
    ...pluginSettingsPageQueryOptions(route_id, scope),
    refetchOnMount: 'always'
  });
  const cacheKey = query.data?.render_mode === 'native_trusted'
    ? preparationKey(query.data, scope)
    : null;
  const retry = () => {
    if (cacheKey) preparedPages.delete(cacheKey);
    setRetrying(true);
    void query.refetch().finally(() => setRetrying(false));
  };
  return (
    <SettingsSectionSurface heightMode="fill">
      {retrying || (!query.isFetchedAfterMount && !query.isError) ? (
        <PluginPageLoading />
      ) : query.isError ? (
        <PluginPageFailure retry={retry} />
      ) : query.data && query.data.render_mode !== 'native_trusted' ? (
        <RestrictedPluginSettingsPage
          key={JSON.stringify([scope, pageRenderEpoch(query.data), query.data.origin_grant])}
          page={query.data}
          retry={retry}
        />
      ) : query.data && cacheKey !== null ? (
        <PublishedPluginSettingsPage
          key={cacheKey}
          cacheKey={cacheKey}
          page={query.data}
          retry={retry}
        />
      ) : (
        <PluginPageLoading />
      )}
    </SettingsSectionSurface>
  );
}

function PublishedPluginSettingsPage({
  page,
  cacheKey,
  retry
}: {
  retry: () => void;
  cacheKey: string;
  page: ConsolePluginSettingsPage;
}) {
  const { i18n } = useTranslation('settings');
  const locale = resolveAppLocale(i18n.resolvedLanguage ?? i18n.language);
  const actor = useAuthStore((state) => state.actor);
  const me = useAuthStore((state) => state.me);
  const [root, setRoot] = useState<HTMLDivElement | null>(null);
  const [prepared, setPrepared] = useState<PreparedPage | null>(
    () => preparedPages.get(cacheKey) ?? null
  );
  const [failed, setFailed] = useState(false);
  const renderEpoch = pageRenderEpoch(page);
  const plan = useMemo<NativeTrustedBlockPreparePlan>(
    () => ({
      runtime: 'native_trusted_block',
      blockId: page.route_id,
      entry: 'default',
      source: page.source,
      normalizedSource: page.source.trim(),
      props: {},
      requiredPermissions: ['ui_block.javascript.native']
    }),
    [page.route_id, page.source]
  );
  const context = useMemo(
    () => ({
      // The page-read authorization grants rendering only. Neither editable
      // source nor feature ownership can grant API operations to this context.
      ...createFrontstageUnavailableBlockContext(plan),
      currentUser: actor
        ? Object.freeze({
            id: actor.id,
            displayName:
              me?.nickname?.trim() || me?.name?.trim() || actor.account,
            permissions: Object.freeze([...page.permissions]),
            policy_fingerprint: page.access_scope.policy_fingerprint,
            isRoot: actor.effective_display_role === 'root'
          })
        : null,
      workspace: { id: actor?.current_workspace_id ?? '' },
      ui: { locale }
    }),
    [
      actor,
      me,
      page.access_scope.policy_fingerprint,
      page.permissions,
      plan,
      locale
    ]
  );

  useEffect(() => {
    const cached = preparedPages.get(cacheKey);
    if (cached) {
      rememberPreparedPage(cacheKey, cached);
      setPrepared(cached);
      return;
    }
    let current = true;
    let loader: ReturnType<typeof createFetchedNativeReactModuleRegistry>;
    try {
      loader = createFetchedNativeReactModuleRegistry({
        modules: page.code_modules,
        hostRegistryFactory: (registrations) =>
          createFrontstageNativeReactModuleRegistry({}, registrations),
        fetchAsset: (asset, signal) =>
          fetchConsolePluginSettingsModuleAsset(
            page.route_id,
            page.applied_plugin_version,
            asset.sha256,
            signal
          )
      });
    } catch {
      setFailed(true);
      return;
    }
    void prepareNativeReactSource({
      frozenSource: page.source,
      requestId: renderEpoch,
      registryFactory: () => loader.registry,
      evaluateArtifact: evaluateFrontstageReactArtifact
    })
      .then((result) => {
        if (!current) return;
        if (!result.ok) {
          setFailed(true);
          return;
        }
        // Resolved components and stylesheet bytes are independent of the loader's
        // in-flight requests and temporary import URLs after preparation completes.
        rememberPreparedPage(cacheKey, result);
        setPrepared(result);
      })
      .catch(() => {
        if (current) setFailed(true);
      })
      .finally(() => loader.dispose());
    return () => {
      current = false;
      loader.dispose();
    };
  }, [page, cacheKey, renderEpoch]);

  if (failed) return <PluginPageFailure retry={retry} />;
  return (
    <>
      <div ref={setRoot} data-testid="plugin-settings-page" />
      {!prepared ? <PluginPageLoading /> : null}
      {prepared && root ? (
        <FrontstageNativeTrustedBlockPortalHost
          root={root}
          renderEpoch={renderEpoch}
          plan={plan}
          component={
            prepared.component as FrontstageNativeTrustedBlockReactComponent
          }
          ctx={context}
          moduleAssets={prepared.moduleAssets}
          moduleSources={prepared.artifact.program.injectedModules.map(
            ({ source }) => source
          )}
          onRuntimeError={() => setFailed(true)}
        />
      ) : null}
    </>
  );
}
