import { ProviderEndpoint } from './endpoint/ProviderEndpoint';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState
} from 'react';
import { useAuthStore } from '../../../../state/auth-store';

import { Button, Form, Input, Select, Space } from 'antd';

import type {
  SettingsModelProviderAuthOperation,
  SettingsModelProviderUsageWindowsResult
} from '../../api/model-providers';

import {
  formatModelContextWindowValue,
  parseModelContextWindowInput
} from './model-context-window';
import { i18nText } from '../../../../shared/i18n/text';
import { type ConfiguredModelEditorValue } from './ModelProviderConfiguredModelModal';

import { ModelProviderAuthorizationCard } from './ModelProviderAuthorizationCard';
export function useModelProviderInstanceController({
  open,
  mode,
  catalogEntry,
  instance,
  cachedModelCatalog,
  defaultIncludedInMain,
  onSubmit,
  onPreviewModels,
  onRevealSecret,
  onAuthenticate,
  onCreateDraft,
  onDiscardDraft,
  onValidate,
  onRefreshUsage,
}: ModelProviderInstanceDrawerProps) {
  const can = useConsoleOperationAccess();
  const actorId = useAuthStore((state) => state.actor?.id);
  const workspaceId = useAuthStore(
    (state) => state.actor?.current_workspace_id
  );
  const [form] = Form.useForm<{
    display_name: string;
    included_in_main: boolean;
    config: Record<string, ModelProviderFormValue>;
  }>();
  const [revealingSecretKey, setRevealingSecretKey] = useState<string | null>(
    null
  );
  const [previewModels, setPreviewModels] = useState<PreviewModelDescriptor[]>(
    []
  );
  const configuredModelKeyRef = useRef(0);
  const [configuredModels, setConfiguredModels] = useState<
    ConfiguredModelRow[]
  >([]);
  const [selectedCachedModelId, setSelectedCachedModelId] = useState<
    string | undefined
  >();
  const [previewToken, setPreviewToken] = useState<string | undefined>();
  const [previewingModels, setPreviewingModels] = useState(false);
  const [usageSnapshot, setUsageSnapshot] =
    useState<SettingsModelProviderUsageWindowsResult | null>(null);
  const [configuredModelEditor, setConfiguredModelEditor] = useState<{
    rowKey: string | null;
    initialValue: ConfiguredModelEditorValue;
  } | null>(null);
  const [authenticationResult, setAuthenticationResult] =
    useState<AuthenticationResult | null>(null);
  const [authenticationError, setAuthenticationError] = useState<string | null>(
    null
  );
  const [authenticationRequestPending, setAuthenticationRequestPending] =
    useState(false);
  const supportsConfigurationValidation =
    catalogEntry?.operational_capabilities.includes('validate_config') ?? false;
  const supportsModelListing =
    catalogEntry?.operational_capabilities.includes('list_models') ?? false;
  const canDetect = instance
    ? can('model_providers.instances.validate') && supportsConfigurationValidation && Boolean(onValidate)
    : can('model_providers.preview.view') && supportsModelListing;
  const [callbackValue, setCallbackValue] = useState('');
  const installationId = catalogEntry?.installation_id;
  const instanceId = instance?.id;
  // Reference identity fences A → B → A without treating a same-ID DTO refresh as a switch.
  const scope = useMemo(
    () => ({ actorId, workspaceId, mode, installationId }),
    [actorId, workspaceId, mode, installationId]
  );
  const target = useMemo(() => ({ scope, instanceId }), [scope, instanceId]);
  const liveTargetRef = useRef<typeof target | null>(null);
  const initializedDrawerRef = useRef<typeof target | null>(null);
  const draftHandoffRef = useRef<{
    from: typeof target;
    to: typeof target;
  } | null>(null);
  const authenticationRequestRef = useRef<object | null>(null);
  const previewRequestRef = useRef<object | null>(null);
  const revealRequestsRef = useRef<Map<string, object> | null>(null);
  const revealSpinnerRef = useRef<object | null>(null);
  const canReveal =
    mode === 'edit' &&
    Boolean(instanceId) &&
    can('model_providers.instances.secrets.reveal');
  const revealAccess = useMemo(
    () => ({ target, canReveal }),
    [target, canReveal]
  );
  const liveRevealAccessRef = useRef<typeof revealAccess | null>(null);
  // Keep fetched plaintext out of both the replacement draft and the first render of a new target.
  const [secretEdits, setSecretEdits] = useState<{
    target: typeof target;
    values: Record<string, string>;
  } | null>(null);
  const [revealedSecrets, setRevealedSecrets] = useState<{
    access: typeof revealAccess;
    values: Record<string, string>;
    visible: Record<string, boolean>;
  } | null>(null);
  const secretDrafts =
    secretEdits?.target === target ? secretEdits.values : undefined;
  const currentReveals =
    canReveal && revealedSecrets?.access === revealAccess
      ? revealedSecrets
      : null;
  const revealedSecretValues = currentReveals?.values;

  useLayoutEffect(() => {
    liveTargetRef.current = open ? target : null;
    return () => {
      liveTargetRef.current = null;
    };
  }, [open, target]);

  const ownsTarget = useCallback((candidate: typeof target) => {
    const actor = useAuthStore.getState().actor;
    return (
      liveTargetRef.current === candidate &&
      actor?.id === candidate.scope.actorId &&
      actor?.current_workspace_id === candidate.scope.workspaceId
    );
  }, []);
  const ownsRevealAccess = useCallback(
    () =>
      ownsTarget(target) &&
      liveRevealAccessRef.current === revealAccess &&
      can('model_providers.instances.secrets.reveal'),
    [target, revealAccess, ownsTarget, can]
  );

  useLayoutEffect(() => {
    liveRevealAccessRef.current = open && canReveal ? revealAccess : null;
    revealRequestsRef.current?.clear();
    revealSpinnerRef.current = null;
    setRevealedSecrets(null);
    setRevealingSecretKey(null);
    return () => {
      liveRevealAccessRef.current = null;
    };
  }, [open, canReveal, revealAccess]);

  const nextConfiguredModelKey = useCallback(() => {
    const key = `configured-model-${configuredModelKeyRef.current}`;
    configuredModelKeyRef.current += 1;
    return key;
  }, []);

  const buildInitialConfiguredModels = useCallback(() => {
    const sourceModels =
      Array.isArray(instance?.configured_models) &&
      instance.configured_models.length > 0
        ? instance.configured_models
        : (instance?.enabled_model_ids ?? []).map((modelId) => ({
            model_id: modelId,
            enabled: true,
            context_window_override_tokens: null,
            supports_multimodal: null,
            pricing_provider_code: 'zero',
            pricing_model_id: 'any'
          }));

    configuredModelKeyRef.current = 0;
    return sourceModels.map((model) => ({
      key: nextConfiguredModelKey(),
      model_id: model.model_id,
      context_window_input: formatModelContextWindowValue(
        model.context_window_override_tokens
      ),
      context_window_error: null,
      supports_multimodal: model.supports_multimodal ?? false,
      enabled: model.enabled,
      pricing_provider_code: model.pricing_provider_code ?? 'zero',
      pricing_model_id: model.pricing_model_id ?? 'any'
    }));
  }, [instance, nextConfiguredModelKey]);

  useLayoutEffect(() => {
    if (!open) {
      initializedDrawerRef.current = null;
      draftHandoffRef.current = null;
      authenticationRequestRef.current = null;
      previewRequestRef.current = null;
      form.resetFields();
      setSecretEdits(null);
      setPreviewModels([]);
      configuredModelKeyRef.current = 0;
      setConfiguredModels([]);
      setSelectedCachedModelId(undefined);
      setPreviewToken(undefined);
      setPreviewingModels(false);
      setUsageSnapshot(null);
      setConfiguredModelEditor(null);
      setAuthenticationResult(null);
      setAuthenticationError(null);
      setAuthenticationRequestPending(false);
      setCallbackValue('');
      return;
    }

    const previousTarget = initializedDrawerRef.current;
    if (previousTarget === target) return;
    initializedDrawerRef.current = target;
    const draftHydration =
      previousTarget &&
      previousTarget.scope === scope &&
      mode === 'create' &&
      !previousTarget.instanceId &&
      instanceId;
    draftHandoffRef.current =
      draftHydration && previousTarget
        ? { from: previousTarget, to: target }
        : null;
    if (!draftHydration) authenticationRequestRef.current = null;
    previewRequestRef.current = null;

    form.resetFields();
    form.setFieldsValue({
      display_name: instance?.display_name ?? catalogEntry?.display_name ?? '',
      included_in_main: instance?.included_in_main ?? defaultIncludedInMain,
      config: buildInitialConfig(mode, catalogEntry, instance)
    });
    setPreviewModels([]);
    setConfiguredModels(buildInitialConfiguredModels());
    setSelectedCachedModelId(undefined);
    setSecretEdits(null);
    setPreviewToken(undefined);
    setPreviewingModels(false);
    setUsageSnapshot(null);
    setConfiguredModelEditor(null);
    setAuthenticationResult((receipt) =>
      draftHydration && receipt?.instance.id === instanceId ? receipt : null
    );
    setAuthenticationError(null);
    setAuthenticationRequestPending(false);
    setCallbackValue('');
  }, [
    buildInitialConfiguredModels,
    catalogEntry,
    defaultIncludedInMain,
    form,
    instance,
    mode,
    open,
    instanceId,
    scope,
    target
  ]);

  useEffect(() => {
    if (!open || !instance || !cachedModelCatalog || previewModels.length > 0) {
      return;
    }

    setPreviewModels(cachedModelCatalog.models);
  }, [cachedModelCatalog, instance, open, previewModels.length]);

  function clearPreviewState() {
    previewRequestRef.current = null;
    setPreviewingModels(false);
    setPreviewModels([]);
    setPreviewToken(undefined);
    setSelectedCachedModelId(undefined);
  }

  function normalizeConfiguredModels(rows: ConfiguredModelRow[]) {
    const normalizedRows: Array<{
      model_id: string;
      enabled: boolean;
      context_window_override_tokens: number | null;
      supports_multimodal: boolean;
      pricing_provider_code: string;
      pricing_model_id: string;
    }> = [];
    const seen = new Set<string>();
    let hasValidationError = false;

    setConfiguredModels((current) =>
      current.map((row) => {
        const parsedContextWindow = parseModelContextWindowInput(
          row.context_window_input
        );
        if (parsedContextWindow.error) {
          hasValidationError = true;
        }

        return {
          ...row,
          context_window_error: parsedContextWindow.error
        };
      })
    );

    for (const row of rows) {
      const normalizedModelId = row.model_id.trim();
      if (!normalizedModelId || seen.has(normalizedModelId)) {
        continue;
      }

      const parsedContextWindow = parseModelContextWindowInput(
        row.context_window_input
      );
      if (parsedContextWindow.error) {
        hasValidationError = true;
        continue;
      }

      seen.add(normalizedModelId);
      normalizedRows.push({
        model_id: normalizedModelId,
        enabled: row.enabled,
        context_window_override_tokens: parsedContextWindow.value,
        supports_multimodal: row.supports_multimodal,
        pricing_provider_code: row.pricing_provider_code,
        pricing_model_id: row.pricing_model_id
      });
    }

    return {
      hasValidationError,
      rows: normalizedRows
    };
  }

  function openConfiguredModelEditor(row?: ConfiguredModelRow) {
    const modelId = row?.model_id ?? selectedCachedModelId ?? '';
    const previewModel = previewModels.find(
      (model) => model.model_id === modelId
    );
    setConfiguredModelEditor({
      rowKey: row?.key ?? null,
      initialValue: {
        model_id: modelId,
        context_window_input: row?.context_window_input ?? '',
        supports_multimodal:
          row?.supports_multimodal ??
          previewModel?.supports_multimodal ??
          false,
        enabled: row?.enabled ?? true,
        pricing_provider_code: row?.pricing_provider_code ?? 'zero',
        pricing_model_id: row?.pricing_model_id ?? 'any'
      }
    });
  }

  function saveConfiguredModel(value: ConfiguredModelEditorValue) {
    setConfiguredModels((current) => {
      if (configuredModelEditor?.rowKey) {
        return current.map((row) =>
          row.key === configuredModelEditor.rowKey
            ? {
                ...row,
                ...value,
                context_window_error: null
              }
            : row
        );
      }
      return [
        ...current,
        {
          key: nextConfiguredModelKey(),
          ...value,
          context_window_error: null
        }
      ];
    });
    setConfiguredModelEditor(null);
  }

  function applyCachedModelSelection(modelId: string | null) {
    setSelectedCachedModelId(modelId ?? undefined);
  }

  function updateSecretDraft(fieldKey: string, value: string) {
    if (!ownsTarget(target)) return;
    setSecretEdits((current) => ({
      target,
      values: {
        ...(current?.target === target ? current.values : undefined),
        [fieldKey]: value
      }
    }));
    clearPreviewState();
  }

  async function handleRevealSecret(fieldKey: string) {
    if (!ownsRevealAccess()) return;
    const request = {};
    const requests = (revealRequestsRef.current ??= new Map());
    requests.set(fieldKey, request);
    revealSpinnerRef.current = request;
    setRevealingSecretKey(fieldKey);

    try {
      const value = await onRevealSecret(fieldKey);
      if (
        !ownsRevealAccess() ||
        requests.get(fieldKey) !== request
      )
        return;
      setRevealedSecrets((current) => {
        const previous = current?.access === revealAccess ? current : null;
        return {
          access: revealAccess,
          values: { ...previous?.values, [fieldKey]: value },
          visible: { ...previous?.visible, [fieldKey]: true }
        };
      });
      clearPreviewState();
    } finally {
      if (ownsRevealAccess()) {
        if (requests.get(fieldKey) === request)
          requests.delete(fieldKey);
        if (revealSpinnerRef.current === request) {
          revealSpinnerRef.current = null;
          setRevealingSecretKey(null);
        }
      }
    }
  }

  const title =
    mode === 'create'
      ? i18nText('settings', 'auto.api_key_authorization_configuration')
      : i18nText('settings', 'auto.edit_api_key_configuration');
  const formSchema = useMemo(
    () =>
      (catalogEntry?.form_schema ?? []).filter(
        (field) => !isPreviewOnlyField(field)
      ),
    [catalogEntry?.form_schema]
  );
  const editableConfigFields = useMemo(
    () =>
      formSchema.filter(
        (field) => !(mode === 'edit' && field.field_type === 'secret')
      ),
    [formSchema, mode]
  );
  const configFieldNames = useMemo(
    () => editableConfigFields.map((field) => ['config', field.key] as const),
    [editableConfigFields]
  );
  const hasEndpointSwitch =
    formSchema.some(
      (field) => field.key === 'full_url' && field.field_type === 'boolean'
    ) && formSchema.some((field) => field.key === 'base_url');
  const visibleFields = hasEndpointSwitch
    ? formSchema.filter((field) => field.key !== 'full_url')
    : formSchema;
  const primaryConfigFields = visibleFields.filter((field) => !field.advanced);
  const advancedConfigFields = visibleFields.filter((field) => field.advanced);
  const buildDraftConfig = useCallback(
    (valuesConfig: Record<string, ModelProviderFormValue>) => {
      const config: Record<string, unknown> = {};

      for (const field of editableConfigFields) {
        const nextValue = valuesConfig?.[field.key];
        if (nextValue === undefined || shouldOmitDraftConfigValue(nextValue)) {
          continue;
        }

        config[field.key] = resolveDraftConfigValue(field, nextValue);
      }

      if (mode === 'edit' && catalogEntry) {
        for (const field of catalogEntry.form_schema) {
          if (field.field_type !== 'secret') {
            continue;
          }

          delete config[field.key];
          const nextSecret =
            secretDrafts?.[field.key] ??
            (ownsRevealAccess()
              ? revealedSecretValues?.[field.key]
              : undefined);
          if (typeof nextSecret === 'string' && nextSecret.length > 0) {
            config[field.key] = nextSecret;
          }
        }
      }
      return config;
    },
    [
      editableConfigFields,
      mode,
      catalogEntry,
      secretDrafts,
      revealedSecretValues,
      ownsRevealAccess
    ]
  );

  const runAuthenticationOperation = useCallback(
    async (operation: SettingsModelProviderAuthOperation) => {
      const canAuthenticate = () =>
        can('model_providers.instances.authenticate') &&
        (Boolean(instance) || can('model_providers.instances.create'));
      if (!ownsTarget(target) || !canAuthenticate()) return;
      const request = {};
      authenticationRequestRef.current = request;
      const ownsRequest = () => authenticationRequestRef.current === request;
      setAuthenticationRequestPending(true);
      setAuthenticationError(null);

      try {
        let result: AuthenticationResult;
        const createDraft =
          operation.type === 'begin' && !instance ? onCreateDraft : undefined;
        if (createDraft && operation.type === 'begin') {
          const values = await form.validateFields([
            ['display_name'],
            ['included_in_main'],
            ...configFieldNames
          ]);
          if (!ownsTarget(target) || !ownsRequest() || !canAuthenticate())
            return;
          result = await createDraft({
            display_name: values.display_name,
            included_in_main: values.included_in_main,
            config: buildDraftConfig(values.config ?? {}),
            operation
          });
        } else {
          result = await onAuthenticate(operation);
        }
        // Only the exact draft named by the create/begin receipt can receive it.
        const handoff = draftHandoffRef.current;
        const adopted =
          createDraft &&
          handoff?.from === target &&
          handoff.to.instanceId === result.instance.id &&
          ownsTarget(handoff.to);
        if (
          (!ownsTarget(target) && !adopted) ||
          !ownsRequest() ||
          !canAuthenticate()
        )
          return;
        setAuthenticationResult(result);
        if (result.status !== 'pending') setCallbackValue('');
        return result;
      } catch (error) {
        if (!ownsTarget(target) || !ownsRequest() || !canAuthenticate()) return;
        setAuthenticationError(
          error instanceof Error
            ? error.message
            : i18nText('settings', 'auto.provider_authentication_failed')
        );
        throw error;
      } finally {
        if (ownsTarget(target) && ownsRequest()) {
          authenticationRequestRef.current = null;
          setAuthenticationRequestPending(false);
        }
      }
    },
    [
      can,
      buildDraftConfig,
      configFieldNames,
      form,
      instance,
      onAuthenticate,
      onCreateDraft,
      ownsTarget,
      target
    ]
  );

  useEffect(() => {
    const userAction = authenticationResult?.user_action;
    if (authenticationResult?.status !== 'pending') {
      return;
    }

    const pollIntervalSeconds = Math.max(
      1,
      userAction?.poll_interval_seconds ?? 5
    );
    const timer = window.setTimeout(() => {
      void runAuthenticationOperation({ type: 'poll' }).catch(() => undefined);
    }, pollIntervalSeconds * 1000);

    return () => window.clearTimeout(timer);
  }, [authenticationResult, runAuthenticationOperation]);

  useEffect(() => {
    const expiresAt = authenticationResult?.user_action?.expires_at;
    if (
      mode !== 'create' ||
      !instance ||
      !onDiscardDraft ||
      authenticationResult?.status !== 'pending' ||
      !expiresAt
    ) {
      return;
    }

    const expiresAtMilliseconds = Date.parse(expiresAt);
    if (!Number.isFinite(expiresAtMilliseconds)) {
      return;
    }

    const timer = window.setTimeout(
      () => {
        void onDiscardDraft().catch(() => undefined);
      },
      Math.max(0, expiresAtMilliseconds - Date.now())
    );
    return () => window.clearTimeout(timer);
  }, [authenticationResult, instance, mode, onDiscardDraft]);

  function updateConfiguredModelRow(
    rowKey: string,
    patch: Partial<
      Pick<
        ConfiguredModelRow,
        | 'model_id'
        | 'context_window_input'
        | 'context_window_error'
        | 'supports_multimodal'
        | 'enabled'
      >
    >
  ) {
    setConfiguredModels((current) =>
      current.map((row) => (row.key === rowKey ? { ...row, ...patch } : row))
    );
  }

  function removeConfiguredModelRow(rowKey: string) {
    setConfiguredModels((current) =>
      current.filter((row) => row.key !== rowKey)
    );
  }

  async function refreshUsageSnapshot(): Promise<SettingsModelProviderUsageWindowsResult> {
    if (!onRefreshUsage) {
      throw new Error('Usage refresh is unavailable.');
    }

    const snapshot = await onRefreshUsage();
    setUsageSnapshot(snapshot);
    return snapshot;
  }

  async function handlePreviewModels() {
    const permission = instance
      ? 'model_providers.instances.validate'
      : 'model_providers.preview.view';
    if (!ownsTarget(target) || !can(permission)) return;
    const request = {};
    previewRequestRef.current = request;
    const ownsRequest = () =>
      ownsTarget(target) && previewRequestRef.current === request;
    setPreviewingModels(true);

    try {
      if (instance && onValidate) {
        await onValidate();
        return;
      }

      const values = await form.validateFields(configFieldNames);
      if (!ownsRequest() || !can(permission)) return;
      const preview = await onPreviewModels(
        buildDraftConfig(values.config ?? {})
      );
      if (!ownsRequest() || !can(permission)) return;
      setPreviewModels(preview.models);
      setSelectedCachedModelId(undefined);
      setPreviewToken(preview.preview_token);
    } catch (error) {
      if (ownsRequest() && can(permission)) throw error;
    } finally {
      if (ownsRequest()) {
        previewRequestRef.current = null;
        setPreviewingModels(false);
      }
    }
  }

  async function handleSubmit() {
    const permission =
      mode === 'create'
        ? 'model_providers.instances.create'
        : 'model_providers.instances.update';
    if (!ownsTarget(target) || !can(permission)) return;
    const fields = [
      ['display_name'],
      ['included_in_main'],
      ...configFieldNames
    ];
    const values = await form.validateFields(fields).catch((error: unknown) => {
      if (ownsTarget(target) && can(permission)) throw error;
      return undefined;
    });
    if (!values || !ownsTarget(target) || !can(permission)) return;
    const normalizedConfiguredModels =
      normalizeConfiguredModels(configuredModels);
    if (normalizedConfiguredModels.hasValidationError) {
      return;
    }

    await onSubmit({
      display_name: values.display_name,
      included_in_main: values.included_in_main,
      config: buildDraftConfig(values.config ?? {}),
      configured_models: normalizedConfiguredModels.rows,
      preview_token: previewToken
    });
  }

  function renderConfigField(field: ModelProviderConfigField) {
    const label = field.label || buildFieldLabel(field.key);

    if (field.key === 'base_url' && hasEndpointSwitch && catalogEntry) {
      return (
        <ProviderEndpoint
          key={field.key}
          label={label}
          protocol={catalogEntry.protocol}
          required={field.required}
          defaultUrl={catalogEntry.default_base_url}
          placeholder={field.placeholder}
          normalizeChatPath={catalogEntry.provider_code === 'openai_compatible'}
        />
      );
    }
    const isSecret = field.field_type === 'secret';
    const useTextArea = isTextAreaField(field.key);
    const useSelect = isSelectConfigField(field);
    const fieldExtra = isSecret
      ? i18nText(
          'settings',
          'auto.sensitive_fields_used_encrypted_storage_echoed_lists_interfaces'
        )
      : (field.description ??
        (field.key === 'base_url'
          ? i18nText(
              'settings',
              'auto.supports_input_standard_openai_compatible_addresses_filled_plug_value_used'
            )
          : undefined));

    if (isSecret && mode === 'edit') {
      const configuredSecret = instance?.config_json[field.key];
      const hasConfiguredSecret =
        typeof configuredSecret === 'string' && configuredSecret.length > 0;

      if (!hasConfiguredSecret) {
        return (
          <Form.Item key={field.key} label={label} extra={fieldExtra}>
            <Input.Password
              aria-label={label}
              autoComplete="off"
              placeholder={
                field.placeholder ?? i18nText('settings', 'auto.please_enter')
              }
              value={secretDrafts?.[field.key] ?? ''}
              onChange={(event) => {
                updateSecretDraft(field.key, event.target.value);
              }}
            />
          </Form.Item>
        );
      }

      const previewSource =
        secretDrafts?.[field.key] ?? String(configuredSecret);
      const previewValue = previewSource
        ? previewSource.includes('****')
          ? previewSource
          : maskSecretPreview(previewSource)
        : i18nText('settings', 'auto.not_configured');

      return (
        <Form.Item
          key={field.key}
          label={label}
          extra={i18nText(
            'settings',
            'auto.leave_blank_retain_key_click_show_view_modify_value'
          )}
        >
          {currentReveals?.visible[field.key] ? (
            <Space.Compact block>
              <Input
                aria-label={label}
                autoComplete="off"
                value={
                  secretDrafts?.[field.key] ??
                  revealedSecretValues?.[field.key] ??
                  ''
                }
                onChange={(event) => {
                  if (ownsRevealAccess())
                    updateSecretDraft(field.key, event.target.value);
                }}
              />
              <Button
                onClick={() => {
                  if (!ownsRevealAccess()) return;
                  clearPreviewState();
                  setRevealedSecrets((current) =>
                    current?.access === revealAccess
                      ? {
                          ...current,
                          visible: { ...current.visible, [field.key]: false }
                        }
                      : current
                  );
                }}
              >
                {i18nText('settings', 'auto.hide')} {label}
              </Button>
            </Space.Compact>
          ) : (
            <Space.Compact block>
              <Input aria-label={label} readOnly value={previewValue} />
              <Button
                disabled={!canReveal}
                loading={canReveal && revealingSecretKey === field.key}
                onClick={() => {
                  void handleRevealSecret(field.key).catch(() => undefined);
                }}
              >
                {i18nText('settings', 'auto.show')} {label}
              </Button>
            </Space.Compact>
          )}
        </Form.Item>
      );
    }

    return (
      <Form.Item
        key={field.key}
        label={label}
        name={['config', field.key]}
        rules={
          field.required && (!isSecret || mode === 'create')
            ? [
                {
                  required: true,
                  message: i18nText('settings', 'auto.please_fill_in', {
                    value1: label
                  })
                }
              ]
            : undefined
        }
        extra={fieldExtra}
      >
        {isSecret ? (
          <Input.Password
            autoComplete="off"
            placeholder={
              field.placeholder ?? i18nText('settings', 'auto.please_enter')
            }
          />
        ) : useSelect ? (
          <Select
            allowClear={!field.required}
            options={buildConfigSelectOptions(field)}
            placeholder={
              field.placeholder ?? i18nText('settings', 'auto.please_enter')
            }
          />
        ) : useTextArea ? (
          <Input.TextArea
            rows={4}
            placeholder={
              field.placeholder ??
              (field.key === 'base_url'
                ? (catalogEntry?.default_base_url ?? '')
                : undefined)
            }
          />
        ) : (
          <Input
            autoComplete={isSecret ? 'off' : undefined}
            placeholder={
              field.placeholder ??
              (field.key === 'base_url'
                ? (catalogEntry?.default_base_url ?? '')
                : undefined)
            }
          />
        )}
      </Form.Item>
    );
  }

  function renderAuthenticationCard() {
    if (!catalogEntry?.auth || (!instance && !onCreateDraft)) {
      return null;
    }
    return (
      <ModelProviderAuthorizationCard
        catalogEntry={catalogEntry}
        result={authenticationResult}
        errorMessage={authenticationError}
        pending={authenticationRequestPending}
        callbackValue={callbackValue}
        onCallbackValueChange={setCallbackValue}
        onBegin={(action) => {
          void runAuthenticationOperation({ type: 'begin', action }).catch(
            () => undefined
          );
        }}
        onSubmit={(value) => {
          void runAuthenticationOperation({ type: 'submit', value }).catch(
            () => undefined
          );
        }}
        onCancel={() => {
          if (mode === 'create' && instance && onDiscardDraft) {
            void onDiscardDraft().catch(() => undefined);
            return;
          }
          void runAuthenticationOperation({ type: 'cancel' }).catch(
            () => undefined
          );
        }}
      />
    );
  }
  return {
    form,
    previewModels,
    configuredModels,
    setConfiguredModels,
    selectedCachedModelId,
    previewingModels,
    usageSnapshot,
    setUsageSnapshot,
    configuredModelEditor,
    setConfiguredModelEditor,
    canDetect,
    nextConfiguredModelKey,
    clearPreviewState,
    openConfiguredModelEditor,
    saveConfiguredModel,
    applyCachedModelSelection,
    title,
    primaryConfigFields,
    advancedConfigFields,
    updateConfiguredModelRow,
    removeConfiguredModelRow,
    refreshUsageSnapshot,
    handlePreviewModels,
    handleSubmit,
    renderConfigField,
    renderAuthenticationCard
  };
}

import {
  type ModelProviderFormValue,
  type ModelProviderConfigField,
  type PreviewModelDescriptor,
  type AuthenticationResult,
  type ConfiguredModelRow,
  isSelectConfigField,
  buildFieldLabel,
  buildConfigSelectOptions,
  resolveDraftConfigValue,
  maskSecretPreview,
  buildInitialConfig,
  isTextAreaField,
  isPreviewOnlyField,
  shouldOmitDraftConfigValue,
  type ModelProviderInstanceDrawerProps
} from './model-provider-instance-config';
