import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useEffect, useMemo, useRef, useState } from 'react';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import ArrowLeftOutlined from '@ant-design/icons/es/icons/ArrowLeftOutlined';
import DatabaseOutlined from '@ant-design/icons/es/icons/DatabaseOutlined';
import CloudServerOutlined from '@ant-design/icons/es/icons/CloudServerOutlined';
import HomeOutlined from '@ant-design/icons/es/icons/HomeOutlined';
import { Alert, Breadcrumb, Button, Flex, Tag, Typography, App } from 'antd';

import { useAuthStore } from '../../../../state/auth-store';
import {
  createSettingsDataModel,
  createSettingsDataModelField,
  createSettingsDataSource,
  deleteSettingsDataModel,
  deleteSettingsDataModelField,
  fetchSettingsDataModelAdvisorFindings,
  fetchSettingsDataModelScopeGrants,
  fetchSettingsDataModelsPage,
  fetchSettingsDataSourceCatalog,
  fetchSettingsDataSources,
  fetchSettingsDataSourceResources,
  discoverSettingsDataSourceResources,
  mapSettingsDataSourceResourceToModel,
  previewSettingsDataSourceResource,
  settingsDataModelAdvisorFindingsQueryKey,
  settingsDataModelsQueryKey,
  settingsDataModelScopeGrantsQueryKey,
  settingsDataSourceCatalogQueryKey,
  settingsDataSourcesQueryKey,
  settingsDataSourceResourcesQueryKey,
  validateSettingsDataSource,
  updateSettingsDataModel,
  updateSettingsDataModelField,
  updateSettingsDataModelScopeGrant,
  type CreateSettingsDataModelFieldInput,
  type CreateSettingsDataModelInput,
  type CreateSettingsDataSourceInput,
  type SettingsCompatibleDataModelTemplate,
  type SettingsDataModel,
  type SettingsDataModelField,
  type SettingsDataModelScopeGrant,
  type SettingsDataSource,
  type SettingsRuntimeExtensionDataSource,
  type SettingsDataSourceRemoteResource,
  type UpdateSettingsDataModelFieldInput,
  type UpdateSettingsDataModelInput,
  type UpdateSettingsDataModelScopeGrantInput
} from '../../api/data-models';
import { DataModelDetail } from '../../components/data-models/DataModelDetail';
import { DataModelTable } from '../../components/data-models/DataModelTable';
import { DataSourcePanel } from '../../components/data-models/DataSourcePanel';
import { DataSourceResourcePreviewDrawer } from '../../components/data-models/DataSourceResourcePreviewDrawer';
import { DataSourceResourcesPanel } from '../../components/data-models/DataSourceResourcesPanel';
import '../../components/data-models/data-model-panel.css';
import { SettingsSectionSurface } from '../../components/SettingsSectionSurface';
import { i18nText } from '../../../../shared/i18n/text';

function getErrorMessage(error: unknown) {
  return error instanceof Error ? error.message : null;
}

const emptyDataSources: SettingsDataSource[] = [];
const emptyModels: SettingsDataModel[] = [];

function isRuntimeExtensionDataSource(
  source: SettingsDataSource | null
): source is SettingsRuntimeExtensionDataSource {
  return source?.backend.kind === 'runtime_extension';
}

function readSourceIdFromLocation() {
  if (typeof window === 'undefined') {
    return null;
  }

  return new URLSearchParams(window.location.search).get('source');
}

function writeSourceIdToLocation(sourceId: string | null) {
  const url = new URL(window.location.href);
  if (sourceId) {
    url.searchParams.set('source', sourceId);
  } else {
    url.searchParams.delete('source');
  }

  window.history.pushState({}, '', `${url.pathname}${url.search}${url.hash}`);
}

export function SettingsDataModelsSection(_props: { canManage?: boolean } = {}) {
  useConsoleOperationAccess();
  const queryClient = useQueryClient();
  const { message: messageApi } = App.useApp();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(
    readSourceIdFromLocation
  );
  const [selectedModelId, setSelectedModelId] = useState<string | null>(null);
  const [editingModelId, setEditingModelId] = useState<string | null>(null);
  const [modelPagination, setModelPagination] = useState({
    sourceId: selectedSourceId,
    page: 1,
    pageSize: 20,
    keyword: ''
  });
  const dataSourcesQuery = useQuery({
    queryKey: settingsDataSourcesQueryKey,
    queryFn: fetchSettingsDataSources
  });
  const catalogQuery = useQuery({
    queryKey: settingsDataSourceCatalogQueryKey,
    queryFn: fetchSettingsDataSourceCatalog
  });

  const sources = dataSourcesQuery.data ?? emptyDataSources;
  const selectedSource = useMemo(
    () => sources.find((source) => source.id === selectedSourceId) ?? null,
    [selectedSourceId, sources]
  );
  const effectiveSourceId = selectedSource?.id ?? null;

  const modelPage = modelPagination.sourceId === effectiveSourceId ? modelPagination.page : 1;
  const modelPageSize = modelPagination.pageSize;
  const modelKeyword = modelPagination.sourceId === effectiveSourceId ? modelPagination.keyword : '';
  const modelsQuery = useQuery({
    queryKey: [...settingsDataModelsQueryKey(effectiveSourceId ?? ''), modelPage, modelPageSize, modelKeyword],
    queryFn: () => fetchSettingsDataModelsPage(
      effectiveSourceId ?? '',
      modelPage,
      modelPageSize,
      modelKeyword ? {
        $or: [
          { title: { $includes: modelKeyword } },
          { code: { $includes: modelKeyword } }
        ]
      } : undefined
    ),
    enabled: Boolean(selectedSource),
    placeholderData: (previous, query) =>
      query?.queryKey[3] === effectiveSourceId && query.queryKey.at(-1) === modelKeyword ? previous : undefined
  });
  const totalModels = modelsQuery.data?.total_count ?? 0;
  const changeModelPage = (page: number, pageSize: number, keyword = modelKeyword) => {
    setModelPagination({ sourceId: effectiveSourceId, page, pageSize, keyword });
    setSelectedModelId(null);
    setEditingModelId(null);
  };

  useEffect(() => {
    if (!modelsQuery.data || modelsQuery.isPlaceholderData) return;
    const lastPage = Math.max(1, Math.ceil(totalModels / modelPageSize));
    if (modelPage > lastPage) {
      setModelPagination({ sourceId: effectiveSourceId, page: lastPage, pageSize: modelPageSize, keyword: modelKeyword });
    }
  }, [effectiveSourceId, modelKeyword, modelPage, modelPageSize, modelsQuery.data, modelsQuery.isPlaceholderData, totalModels]);

  const selectedRuntimeExtensionDataSource = isRuntimeExtensionDataSource(
    selectedSource
  )
    ? selectedSource
    : null;
  const resourcesQuery = useQuery({
    queryKey: settingsDataSourceResourcesQueryKey(
      selectedRuntimeExtensionDataSource?.id ?? ''
    ),
    queryFn: () =>
      fetchSettingsDataSourceResources(
        selectedRuntimeExtensionDataSource?.id ?? ''
      ),
    enabled:
      selectedRuntimeExtensionDataSource?.capabilities
        .can_discover_resources === true
  });

  const models = modelsQuery.isPlaceholderData ? emptyModels : modelsQuery.data?.items ?? emptyModels;
  const editingModel = useMemo(
    () => models.find((model) => model.id === editingModelId) ?? null,
    [editingModelId, models]
  );
  const previousEffectiveSourceIdRef = useRef(effectiveSourceId);

  useEffect(() => {
    const previousEffectiveSourceId = previousEffectiveSourceIdRef.current;
    previousEffectiveSourceIdRef.current = effectiveSourceId;

    if (
      previousEffectiveSourceId !== null &&
      previousEffectiveSourceId !== effectiveSourceId
    ) {
      setSelectedModelId(null);
      setEditingModelId(null);
      setModelPagination((current) => ({ ...current, sourceId: effectiveSourceId, page: 1, keyword: '' }));
    }
  }, [effectiveSourceId]);

  useEffect(() => {
    const handlePopState = () => {
      setSelectedSourceId(readSourceIdFromLocation());
    };

    window.addEventListener('popstate', handlePopState);
    return () => window.removeEventListener('popstate', handlePopState);
  }, []);

  useEffect(() => {
    if (
      selectedSourceId &&
      !dataSourcesQuery.isLoading &&
      !sources.some((source) => source.id === selectedSourceId)
    ) {
      setSelectedSourceId(null);
      writeSourceIdToLocation(null);
    }
  }, [dataSourcesQuery.isLoading, selectedSourceId, sources]);

  const openSourceManager = (sourceId: string) => {
    setSelectedSourceId(sourceId);
    writeSourceIdToLocation(sourceId);
  };

  const closeSourceManager = () => {
    setSelectedSourceId(null);
    setSelectedModelId(null);
    setEditingModelId(null);
    writeSourceIdToLocation(null);
  };

  const createDataSourceMutation = useMutation({
    mutationFn: (input: CreateSettingsDataSourceInput) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return createSettingsDataSource(input, csrfToken);
    },
    onSuccess: async (dataSource) => {
      messageApi.success(i18nText('settings', 'auto.data_source_created'));
      await queryClient.invalidateQueries({
        queryKey: settingsDataSourcesQueryKey
      });
      openSourceManager(dataSource.id);
    }
  });

  const validateDataSourceMutation = useMutation({
    mutationFn: (dataSource: SettingsRuntimeExtensionDataSource) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return validateSettingsDataSource(dataSource.id, csrfToken);
    },
    onSuccess: async () => {
      messageApi.success(i18nText('settings', 'auto.data_source_ready'));
      await queryClient.invalidateQueries({
        queryKey: settingsDataSourcesQueryKey
      });
    }
  });

  const discoverResourcesMutation = useMutation({
    mutationFn: (dataSource: SettingsRuntimeExtensionDataSource) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return discoverSettingsDataSourceResources(dataSource.id, csrfToken);
    },
    onSuccess: async (_result, dataSource) => {
      await queryClient.invalidateQueries({
        queryKey: settingsDataSourceResourcesQueryKey(dataSource.id)
      });
    }
  });

  const previewSourceId = selectedRuntimeExtensionDataSource?.id ?? null;
  const previewActorId = useAuthStore((state) => state.actor?.id);
  const previewWorkspaceId = useAuthStore((state) => state.actor?.current_workspace_id);
  const [previewVisit, setPreviewVisit] = useState({
    sourceId: previewSourceId, actorId: previewActorId, workspaceId: previewWorkspaceId, csrfToken
  });
  if (
    previewVisit.sourceId !== previewSourceId ||
    previewVisit.actorId !== previewActorId ||
    previewVisit.workspaceId !== previewWorkspaceId ||
    previewVisit.csrfToken !== csrfToken
  ) {
    // A return to the same source still starts a new visit. Retire the
    // previous identity in render, before publishing any status for it.
    setPreviewVisit({ sourceId: previewSourceId, actorId: previewActorId, workspaceId: previewWorkspaceId, csrfToken });
  }
  const previewResourceMutation = useMutation({
    mutationFn: ({ visit, resource }: {
      visit: typeof previewVisit;
      resource: SettingsDataSourceRemoteResource;
    }) => {
      if (!visit.csrfToken) {
        throw new Error('missing csrf token');
      }
      if (!visit.sourceId) {
        throw new Error('missing preview source');
      }
      return previewSettingsDataSourceResource(visit.sourceId, resource.resource_key, visit.csrfToken);
    }
  });
  // The mutation observer already tracks only the latest call. Do not copy
  // its results into local state from a callback on each completed request.
  const currentPreview = previewResourceMutation.variables?.visit === previewVisit
    ? previewResourceMutation
    : null;

  const mapResourceMutation = useMutation({
    mutationFn: ({
      dataSource,
      resource,
      template
    }: {
      dataSource: SettingsRuntimeExtensionDataSource;
      resource: SettingsDataSourceRemoteResource;
      template: SettingsCompatibleDataModelTemplate;
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return mapSettingsDataSourceResourceToModel(
        dataSource.id,
        {
          resource_key: resource.resource_key,
          template_provider: template.template_provider,
          template_code: template.template_code,
          template_version: template.template_version
        },
        csrfToken
      );
    },
    onSuccess: async (model, { dataSource }) => {
      messageApi.success(i18nText('settings', 'auto.data_model_created'));
      setSelectedModelId(model.id);
      await queryClient.invalidateQueries({
        queryKey: settingsDataModelsQueryKey(dataSource.id)
      });
    }
  });

  const scopeGrantsQuery = useQuery({
    queryKey: settingsDataModelScopeGrantsQueryKey(editingModel?.id ?? ''),
    queryFn: () => fetchSettingsDataModelScopeGrants(editingModel?.id ?? ''),
    enabled: Boolean(editingModel)
  });

  const advisorQuery = useQuery({
    queryKey: settingsDataModelAdvisorFindingsQueryKey(editingModel?.id ?? ''),
    queryFn: () =>
      fetchSettingsDataModelAdvisorFindings(editingModel?.id ?? ''),
    enabled: Boolean(editingModel)
  });

  const updateModelMutation = useMutation({
    mutationFn: ({
      model,
      input
    }: {
      model: SettingsDataModel;
      input: UpdateSettingsDataModelInput;
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return updateSettingsDataModel(model.id, input, csrfToken);
    },
    onSuccess: async () => {
      messageApi.success(i18nText('settings', 'auto.data_model_saved'));
      if (effectiveSourceId) {
        await queryClient.invalidateQueries({
          queryKey: settingsDataModelsQueryKey(effectiveSourceId)
        });
      }
    }
  });

  const createModelMutation = useMutation({
    mutationFn: (input: CreateSettingsDataModelInput) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return createSettingsDataModel(input, csrfToken);
    },
    onSuccess: async (model) => {
      messageApi.success(i18nText('settings', 'auto.data_model_created'));
      setSelectedModelId(model.id);
      if (effectiveSourceId) {
        await queryClient.invalidateQueries({
          queryKey: settingsDataModelsQueryKey(effectiveSourceId)
        });
      }
    }
  });

  const deleteModelMutation = useMutation({
    mutationFn: (model: SettingsDataModel) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return deleteSettingsDataModel(model.id, csrfToken);
    },
    onSuccess: async (_result, model) => {
      messageApi.success(i18nText('settings', 'auto.data_model_deleted'));
      if (selectedModelId === model.id) {
        setSelectedModelId(null);
      }
      if (editingModelId === model.id) {
        setEditingModelId(null);
      }
      if (effectiveSourceId) {
        await queryClient.invalidateQueries({
          queryKey: settingsDataModelsQueryKey(effectiveSourceId)
        });
      }
    }
  });

  const createFieldMutation = useMutation({
    mutationFn: ({
      model,
      input
    }: {
      model: SettingsDataModel;
      input: CreateSettingsDataModelFieldInput;
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return createSettingsDataModelField(model.id, input, csrfToken);
    },
    onSuccess: async () => {
      messageApi.success(i18nText('settings', 'auto.field_created'));
      if (effectiveSourceId) {
        await queryClient.invalidateQueries({
          queryKey: settingsDataModelsQueryKey(effectiveSourceId)
        });
      }
    }
  });

  const updateFieldMutation = useMutation({
    mutationFn: ({
      model,
      field,
      input
    }: {
      model: SettingsDataModel;
      field: SettingsDataModelField;
      input: UpdateSettingsDataModelFieldInput;
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return updateSettingsDataModelField(model.id, field.id, input, csrfToken);
    },
    onSuccess: async () => {
      messageApi.success(i18nText('settings', 'auto.field_saved'));
      if (effectiveSourceId) {
        await queryClient.invalidateQueries({
          queryKey: settingsDataModelsQueryKey(effectiveSourceId)
        });
      }
    }
  });

  const deleteFieldMutation = useMutation({
    mutationFn: ({
      model,
      field
    }: {
      model: SettingsDataModel;
      field: SettingsDataModelField;
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return deleteSettingsDataModelField(model.id, field.id, csrfToken);
    },
    onSuccess: async () => {
      messageApi.success(i18nText('settings', 'auto.field_deleted'));
      if (effectiveSourceId) {
        await queryClient.invalidateQueries({
          queryKey: settingsDataModelsQueryKey(effectiveSourceId)
        });
      }
    }
  });

  const saveGrantMutation = useMutation({
    mutationFn: ({
      grant,
      input
    }: {
      grant: SettingsDataModelScopeGrant;
      input: UpdateSettingsDataModelScopeGrantInput;
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return updateSettingsDataModelScopeGrant(
        grant.data_model_id,
        grant.id,
        input,
        csrfToken
      );
    },
    onSuccess: async (_result, variables) => {
      await queryClient.invalidateQueries({
        queryKey: settingsDataModelScopeGrantsQueryKey(
          variables.grant.data_model_id
        )
      });
    }
  });

  const errorMessage =
    getErrorMessage(dataSourcesQuery.error) ??
    getErrorMessage(catalogQuery.error) ??
    getErrorMessage(resourcesQuery.error) ??
    getErrorMessage(modelsQuery.error) ??
    getErrorMessage(scopeGrantsQuery.error) ??
    getErrorMessage(advisorQuery.error) ??
    (editingModel ? null : getErrorMessage(updateModelMutation.error)) ??
    getErrorMessage(createModelMutation.error) ??
    getErrorMessage(deleteModelMutation.error) ??
    getErrorMessage(createFieldMutation.error) ??
    getErrorMessage(updateFieldMutation.error) ??
    getErrorMessage(deleteFieldMutation.error) ??
    getErrorMessage(saveGrantMutation.error) ??
    getErrorMessage(validateDataSourceMutation.error) ??
    getErrorMessage(discoverResourcesMutation.error) ??
    getErrorMessage(currentPreview?.error) ??
    getErrorMessage(mapResourceMutation.error);

  return (
    <SettingsSectionSurface
      heightMode="fill"
      status={
        errorMessage ? (
          <Alert type="error" showIcon title={errorMessage} />
        ) : null
      }
    >
      <div className="data-model-panel">
        {selectedSource ? (
          <Flex
            vertical
            gap={16}
            className={`data-model-panel__models${selectedSource.id === 'main' ? ' data-model-panel__models--main' : ''}`}
          >
            <div className="data-model-panel__manager-head">
              <Breadcrumb
                items={[
                  {
                    title: (
                      <Button
                        type="link"
                        icon={<HomeOutlined aria-hidden="true" />}
                        className="data-model-panel__breadcrumb-link"
                        onClick={closeSourceManager}
                      >
                        {i18nText('settings', 'auto.data_source_management')}
                      </Button>
                    )
                  },
                  { title: selectedSource.display_name }
                ]}
              />

              <Flex
                align="center"
                className="data-model-panel__manager-title-row"
                gap={12}
                wrap="wrap"
              >
                <Button
                  aria-label={i18nText('settings', 'auto.back')}
                  className="data-model-panel__back-button"
                  icon={<ArrowLeftOutlined aria-hidden="true" />}
                  onClick={closeSourceManager}
                  type="text"
                />
                <div
                  className={`data-model-panel__source-icon-wrapper ${selectedSource.backend.kind} small`}
                >
                  {selectedSource.backend.kind === 'core' ? (
                    <DatabaseOutlined aria-hidden="true" />
                  ) : (
                    <CloudServerOutlined aria-hidden="true" />
                  )}
                </div>
                <Typography.Title
                  level={4}
                  className="data-model-panel__section-title"
                  style={{ margin: 0, lineHeight: '24px' }}
                >
                  {selectedSource.display_name}
                </Typography.Title>
                <Tag
                  color={
                    selectedSource.status === 'ready' ? 'success' : 'default'
                  }
                  style={{ borderRadius: 12, margin: 0 }}
                >
                  {selectedSource.status === 'ready'
                    ? i18nText('settings', 'auto.ready')
                    : selectedSource.status}
                </Tag>
                {selectedRuntimeExtensionDataSource ? (
                  <Typography.Text type="secondary" style={{ fontSize: 13 }}>
                    <code className="data-model-panel__code-badge">
                      {selectedRuntimeExtensionDataSource.backend.source_code}
                    </code>
                  </Typography.Text>
                ) : null}
              </Flex>
            </div>
            {selectedRuntimeExtensionDataSource ? (
              <DataSourceResourcesPanel
                dataSource={selectedRuntimeExtensionDataSource}
                resources={resourcesQuery.data?.entries ?? []}
                loading={resourcesQuery.isLoading}
                validating={validateDataSourceMutation.isPending}
                discovering={discoverResourcesMutation.isPending}
                previewingResourceKey={
                  currentPreview?.isPending
                    ? currentPreview.variables.resource.resource_key
                    : null
                }
                mappingResourceKey={
                  mapResourceMutation.isPending
                    ? (mapResourceMutation.variables?.resource.resource_key ??
                      null)
                    : null
                }
                onValidate={() =>
                  validateDataSourceMutation.mutate(
                    selectedRuntimeExtensionDataSource
                  )
                }
                onDiscover={() =>
                  discoverResourcesMutation.mutate(
                    selectedRuntimeExtensionDataSource
                  )
                }
                onPreview={(resource) =>
                  previewResourceMutation.mutate({
                    visit: previewVisit,
                    resource
                  })
                }
                onMap={(resource, template) =>
                  mapResourceMutation.mutate({
                    dataSource: selectedRuntimeExtensionDataSource,
                    resource,
                    template
                  })
                }
              />
            ) : null}
            {selectedRuntimeExtensionDataSource && currentPreview?.isSuccess ? (
              <DataSourceResourcePreviewDrawer
                dataSource={selectedRuntimeExtensionDataSource}
                resource={currentPreview.variables.resource}
                preview={currentPreview.data}
                onClose={previewResourceMutation.reset}
              />
            ) : null}
            <DataModelTable
              models={models}
              selectedSource={selectedSource}
              selectedModelId={selectedModelId}
              loading={modelsQuery.isFetching}
              page={modelPage}
              pageSize={modelPageSize}
              total={totalModels}
              onPageChange={changeModelPage}
              onSearch={(value) => changeModelPage(1, modelPageSize, value.trim())}
              saving={
                createModelMutation.isPending ||
                updateModelMutation.isPending ||
                deleteModelMutation.isPending
              }
              onSelectModel={(model) => setSelectedModelId(model.id)}
              onEditModel={(model) => {
                setSelectedModelId(model.id);
                setEditingModelId(model.id);
              }}
              onDeleteModel={(model) => deleteModelMutation.mutate(model)}
              onCreateModel={(input) => createModelMutation.mutate(input)}
              onUpdateModel={(model, input) =>
                updateModelMutation.mutate({ model, input })
              }
            />

            {editingModel && (
              <DataModelDetail
                key={editingModel.id}
                model={editingModel}
                grants={scopeGrantsQuery.data ?? []}
                grantsLoading={scopeGrantsQuery.isLoading}
                grantsSaving={saveGrantMutation.isPending}
                advisorFindings={advisorQuery.data ?? []}
                advisorLoading={advisorQuery.isLoading}
                modelSaving={updateModelMutation.isPending}
                modelSaveError={getErrorMessage(updateModelMutation.error)}
                fieldSaving={
                  createFieldMutation.isPending ||
                  updateFieldMutation.isPending ||
                  deleteFieldMutation.isPending
                }
                onClose={() => {
                  updateModelMutation.reset();
                  setEditingModelId(null);
                }}
                onUpdateModel={(input) =>
                  updateModelMutation.mutate(
                    { model: editingModel, input },
                    { onSuccess: () => setEditingModelId(null) }
                  )
                }
                onCreateField={(input) =>
                  createFieldMutation.mutate({ model: editingModel, input })
                }
                onUpdateField={(field, input) =>
                  updateFieldMutation.mutate({
                    model: editingModel,
                    field,
                    input
                  })
                }
                onDeleteField={(field) =>
                  deleteFieldMutation.mutate({ model: editingModel, field })
                }
                onSaveGrant={(grant, input) =>
                  saveGrantMutation.mutate({ grant, input })
                }
              />
            )}
          </Flex>
        ) : (
          <DataSourcePanel
            dataSources={sources}
            catalog={catalogQuery.data?.entries ?? []}
            loading={dataSourcesQuery.isLoading || catalogQuery.isLoading}
            creating={createDataSourceMutation.isPending}
            creationErrorMessage={getErrorMessage(
              createDataSourceMutation.error
            )}
            onRefresh={async () => {
              await Promise.all([
                dataSourcesQuery.refetch(),
                catalogQuery.refetch()
              ]);
            }}
            onOpenDataSource={openSourceManager}
            onCreateDataSource={(input) =>
              createDataSourceMutation.mutateAsync(input).then(() => undefined)
            }
          />
        )}
      </div>
    </SettingsSectionSurface>
  );
}
