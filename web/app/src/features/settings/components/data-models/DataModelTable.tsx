import { useTranslation } from 'react-i18next';
import { dataModelStatusHelpKey } from './data-model-help-text';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useState } from 'react';

import {
  Button,
  Flex,
  Form,
  Input,
  Grid,
  Modal,
  Space,
  Switch,
  Tag,
  Typography,
  App
} from 'antd';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import EditOutlined from '@ant-design/icons/es/icons/EditOutlined';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import CheckCircleOutlined from '@ant-design/icons/es/icons/CheckCircleOutlined';
import ExclamationCircleOutlined from '@ant-design/icons/es/icons/ExclamationCircleOutlined';
import StopOutlined from '@ant-design/icons/es/icons/StopOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { useAuthStore } from '../../../../state/auth-store';
import {
  updateSettingsDataSourceDefaults,
  fetchSettingsCompatibleDataModelTemplates,
  settingsCompatibleDataModelTemplatesQueryKey,
  settingsDataSourcesQueryKey,
  type UpdateSettingsDataSourceDefaultsInput,
  type CreateSettingsDataModelInput,
  type SettingsDataModel,
  type SettingsDataSource,
  type UpdateSettingsDataModelInput
} from '../../api/data-models';
import { DataModelFormDrawer } from './DataModelFormDrawer';
import { DataModelHelpTooltip } from './DataModelHelpTooltip';
import { i18nText } from '../../../../shared/i18n/text';

import { DataTable, NumberedPaginationBar, type DataTableColumn } from '../../../../shared/ui/data-table/DataTable';
import { usePersistedDataTableConfiguration } from '../../../../shared/ui/data-table/data-table-state';

const MODEL_PAGE_SIZES = [10, 20, 50, 100];

type DefaultDataModelStatus =
  UpdateSettingsDataSourceDefaultsInput['default_data_model_status'];

function isApiOpen(status: DefaultDataModelStatus) {
  return status === 'published';
}

function apiOpenStatus(apiOpen: boolean): DefaultDataModelStatus {
  return apiOpen ? 'published' : 'draft';
}

function getStatusTag(status: string) {
  switch (status) {
    case 'published':
      return (
        <Tag
          color="success"
          style={{ borderRadius: 6, margin: 0 }}
          icon={<CheckCircleOutlined />}
        >
          {i18nText('settings', 'auto.open_api')}
        </Tag>
      );
    case 'draft':
      return (
        <Tag
          color="default"
          style={{ borderRadius: 6, margin: 0 }}
          icon={<EditOutlined />}
        >
          {i18nText('settings', 'auto.closed')}
        </Tag>
      );
    case 'disabled':
      return (
        <Tag
          color="warning"
          style={{ borderRadius: 6, margin: 0 }}
          icon={<StopOutlined />}
        >
          {i18nText('settings', 'auto.deactivated')}
        </Tag>
      );
    case 'broken':
      return (
        <Tag
          color="error"
          style={{ borderRadius: 6, margin: 0 }}
          icon={<ExclamationCircleOutlined />}
        >
          {i18nText('settings', 'auto.abnormal')}
        </Tag>
      );
    default:
      return <Tag style={{ borderRadius: 6, margin: 0 }}>{status}</Tag>;
  }
}

function useDataModelTableController({
  models,
  selectedSource,
  selectedModelId,
  loading,
  saving,
  onSelectModel,
  onEditModel,
  onDeleteModel,
  onCreateModel,
  onUpdateModel
}: {
  models: SettingsDataModel[];
  page: number;
  pageSize: number;
  total: number;
  onPageChange: (page: number, pageSize: number) => void;
  onSearch?: (value: string) => void;
  selectedSource: SettingsDataSource | null;
  selectedModelId: string | null;
  loading: boolean;
  saving: boolean;
  canManage?: boolean;
  onSelectModel: (model: SettingsDataModel) => void;
  onEditModel: (model: SettingsDataModel) => void;
  onDeleteModel: (model: SettingsDataModel) => void;
  onCreateModel: (input: CreateSettingsDataModelInput) => void;
  onUpdateModel: (
    model: SettingsDataModel,
    input: UpdateSettingsDataModelInput
  ) => void;
}) {
  const can = useConsoleOperationAccess();
  const { message } = App.useApp();
  const screens = Grid.useBreakpoint();
  const useMobileList = Boolean(screens.xs && !screens.md);

  const csrfToken = useAuthStore((state) => state.csrfToken);
  const queryClient = useQueryClient();

  const updateDefaultsMutation = useMutation({
    mutationFn: ({
      source,
      patch
    }: {
      source: SettingsDataSource;
      patch: UpdateSettingsDataSourceDefaultsInput;
    }): Promise<SettingsDataSource> => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      return updateSettingsDataSourceDefaults(source.id, patch, csrfToken);
    },
    onSuccess: async () => {
      message.success(i18nText('settings', 'auto.default_state_saved'));
      await queryClient.invalidateQueries({
        queryKey: settingsDataSourcesQueryKey
      });
    }
  });

  const [drawerState, setDrawerState] = useState<
    | { open: false; mode: 'create'; model: null }
    | { open: true; mode: 'create'; model: null }
  >({ open: false, mode: 'create', model: null });
  const [deleteTarget, setDeleteTarget] = useState<SettingsDataModel | null>(
    null
  );
  const compatibleTemplatesQuery = useQuery({
    queryKey: settingsCompatibleDataModelTemplatesQueryKey(
      selectedSource?.id ?? ''
    ),
    queryFn: () =>
      fetchSettingsCompatibleDataModelTemplates(selectedSource?.id ?? ''),
    enabled:
      drawerState.open &&
      drawerState.mode === 'create' &&
      selectedSource?.id === 'main'
  });

  const columns: Array<DataTableColumn<SettingsDataModel>> = [
    {
      title: i18nText('settings', 'auto.data_model_table_name'),
      dataIndex: 'title',
      key: 'title',
      width: 220,
      sizing: 'fill',
      render: (_, model) => (
        <Typography.Text strong className="data-model-panel__model-title">
          {model.title}
        </Typography.Text>
      )
    },
    {
      title: 'Code',
      dataIndex: 'code',
      key: 'code',
      width: 280,
      ellipsis: true,
      render: (_, model) => (
        <code className="data-model-panel__code-badge" title={model.code}>
          {model.code}
        </code>
      )
    },
    {
      title: i18nText('settings', 'auto.api_status'),
      dataIndex: 'status',
      key: 'status',
      width: 140,
      render: (_, model) => getStatusTag(model.status)
    },
    {
      title: i18nText('settings', 'auto.external_resource_key'),
      dataIndex: 'external_resource_key',
      key: 'external_resource_key',
      width: 180,
      render: (_, model) =>
        model.source_kind === 'external_source' ? (
          <Typography.Text type="secondary">
            {model.external_resource_key ?? '-'}
          </Typography.Text>
        ) : (
          <Typography.Text type="secondary">-</Typography.Text>
        )
    },
    {
      title: i18nText('settings', 'auto.number_of_fields'),
      key: 'fields',
      width: 96,
      render: (_, model) => (
        <Tag style={{ borderRadius: 6, margin: 0 }}>{model.fields.length}</Tag>
      )
    },
    {
      title: i18nText('settings', 'auto.operation'),
      key: 'actions',
      width: 160,
      render: (_, model) => {
        const canDeleteModel = model.capabilities.can_delete;

        return (
          <Space size={12}>
            <Button
              type="link"
              size="small"
              icon={<EditOutlined aria-hidden="true" />}
              style={{ padding: 0 }}
              onClick={(event) => {
                event.stopPropagation();
                onEditModel(model);
              }}
            >
              {i18nText('settings', can('model_definitions.update') ? 'auto.edit' : 'auto.view')}
            </Button>
            {canDeleteModel ? (
              <Button
                danger
                type="link"
                size="small"
                icon={<DeleteOutlined aria-hidden="true" />}
                style={{ padding: 0 }}
                aria-label={i18nText('settings', 'auto.delete_data_table', {
                  value1: model.title
                })}
                disabled={!can('delete_model')}
                onClick={(event) => {
                  event.stopPropagation();
                  setDeleteTarget(model);
                }}
              >
                {i18nText('settings', 'auto.delete')}
              </Button>
            ) : null}
          </Space>
        );
      }
    }
  ];
  return {
    selectedSource, can, setDrawerState, updateDefaultsMutation, useMobileList,
    loading, columns, models, selectedModelId, onSelectModel, onEditModel,
    setDeleteTarget, drawerState, compatibleTemplatesQuery, message, saving,
    onCreateModel, onUpdateModel, deleteTarget, onDeleteModel
  };
}

export function DataModelTable(props: Parameters<typeof useDataModelTableController>[0]) {
  const {
    selectedSource, can, setDrawerState, updateDefaultsMutation, useMobileList,
    loading, columns, models, selectedModelId, onSelectModel, onEditModel,
    setDeleteTarget, drawerState, compatibleTemplatesQuery, saving,
    onCreateModel, onUpdateModel, deleteTarget, onDeleteModel
  } = useDataModelTableController(props);

  const { t } = useTranslation('settings');
  const configuration = usePersistedDataTableConfiguration({
    columns,
    storageKey: 'settings.data-models'
  });
  const pagination = {
    page: props.page,
    pageSize: props.pageSize,
    total: props.total,
    onPageChange: props.onPageChange,
    pageSizeOptions: MODEL_PAGE_SIZES
  };

  return (
    <Flex vertical gap={16} className="data-model-panel__table-container">
      <Flex
        align="center"
        justify="space-between"
        className="data-model-panel__table-head"
        wrap="wrap"
        gap={16}
      >
        <span className="data-model-panel__sr-only">
          {i18nText('settings', 'auto.data_sheet')}
        </span>
        <Flex align="center" gap={12} wrap="wrap" className="data-model-panel__table-filters">
          {selectedSource && (
            <Input.Search
              key={selectedSource.id}
              allowClear
              aria-label={i18nText('settings', 'auto.search_data_models')}
              placeholder={i18nText('settings', 'auto.search_data_models')}
              className="data-model-panel__table-search"
              onSearch={props.onSearch}
            />
          )}
          {selectedSource && (
            <Form
              layout="inline"
              style={{
                margin: 0,
                display: 'inline-flex',
                alignItems: 'center',
                gap: 12
              }}
            >
              <Form.Item style={{ margin: 0 }}>
                <Flex align="center" gap={6}>
                  <label
                    htmlFor="data-source-default-api-open"
                    className="data-model-panel__sr-only"
                  >
                    {i18nText('settings', 'auto.default_open_api')}
                  </label>
                  <Switch
                    id="data-source-default-api-open"
                    aria-label={i18nText('settings', 'auto.default_open_api')}
                    checked={isApiOpen(selectedSource.default_data_model_status)}
                    checkedChildren={i18nText('settings', 'auto.open')}
                    unCheckedChildren={i18nText('settings', 'auto.closed')}
                    disabled={
                      !can('data_sources.defaults.update') ||
                      !selectedSource.capabilities.can_update_defaults ||
                      updateDefaultsMutation.isPending
                    }
                    onChange={(value) =>
                      can('data_sources.defaults.update') && updateDefaultsMutation.mutate({
                        source: selectedSource,
                        patch: {
                          default_data_model_status: apiOpenStatus(value)
                        }
                      })
                    }
                  />
                  <DataModelHelpTooltip
                    decorative
                    label={i18nText('settings', 'auto.default_open_api')}
                    title={t(dataModelStatusHelpKey)}
                  />
                </Flex>
              </Form.Item>
            </Form>
          )}
        </Flex>
        {selectedSource?.id === 'main' &&
        selectedSource.capabilities.can_create_data_model ? (
          <Button
            type="primary"
            className="data-model-panel__table-create"
            icon={<PlusOutlined aria-hidden="true" />}
            disabled={!can('model_definitions.create')}
            onClick={() =>
              setDrawerState({ open: true, mode: 'create', model: null })
            }
          >
            {i18nText('settings', 'auto.create_new_data_table')}
          </Button>
        ) : null}
      </Flex>
      {!useMobileList ? (
        <DataTable
          {...pagination}
          configuration={configuration}
          rowKey="id"
          loading={loading}
          columns={columns}
          dataSource={models}
          className="data-model-panel__models-table"
          rowSelection={{
            type: 'radio',
            selectedRowKeys: selectedModelId ? [selectedModelId] : [],
            onChange: ([modelId]) => {
              const model = models.find((item) => item.id === modelId);
              if (model) {
                onSelectModel(model);
              }
            }
          }}
          onRow={(model) => ({
            onClick: () => onSelectModel(model),
            style: { cursor: 'pointer' }
          })}
        />
      ) : null}
      {useMobileList ? (
        <div className="data-model-panel__mobile-list">
          {models.map((model) => (
            <div
              key={model.id}
              role="button"
              tabIndex={0}
              className="data-model-panel__mobile-item data-model-panel__mobile-item--clickable"
              onClick={() => onSelectModel(model)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                  onSelectModel(model);
                }
              }}
            >
              <Flex
                align="center"
                justify="space-between"
                style={{ width: '100%' }}
              >
                <Space orientation="vertical" size={2}>
                  <Typography.Text strong>{model.title}</Typography.Text>
                  <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                    {model.code}
                  </Typography.Text>
                  {model.source_kind === 'external_source' &&
                  model.external_resource_key ? (
                    <Typography.Text type="secondary" style={{ fontSize: 'var(--ant-font-size-sm, 12px)' }}>
                      {i18nText('settings', 'auto.external_resource_key')}：
                      {model.external_resource_key}
                    </Typography.Text>
                  ) : null}
                </Space>
                <Tag style={{ borderRadius: 6, margin: 0 }}>
                  {model.fields.length} {i18nText('settings', 'auto.field')}
                </Tag>
              </Flex>
              <Flex gap={6} style={{ marginTop: 12 }} wrap="wrap">
                {getStatusTag(model.status)}
              </Flex>
              <span
                className="data-model-panel__mobile-actions"
                style={{
                  marginTop: 12,
                  display: 'flex',
                  justifyContent: 'flex-end',
                  width: '100%'
                }}
              >
                {(
                  <Space size={16}>
                    <Button
                      type="link"
                      size="small"
                      icon={<EditOutlined aria-hidden="true" />}
                      style={{ padding: 0 }}
                      onClick={(event) => {
                        event.stopPropagation();
                        onEditModel(model);
                      }}
                    >
                      {i18nText('settings', can('model_definitions.update') ? 'auto.edit' : 'auto.view')}
                    </Button>
                    {model.capabilities.can_delete ? (
                      <Button
                        danger
                        type="link"
                        size="small"
                        icon={<DeleteOutlined aria-hidden="true" />}
                        style={{ padding: 0 }}
                        aria-label={i18nText(
                          'settings',
                          'auto.delete_data_table',
                          { value1: model.title }
                        )}
                        disabled={!can('delete_model')}
                        onClick={(event) => {
                          event.stopPropagation();
                          setDeleteTarget(model);
                        }}
                      >
                        {i18nText('settings', 'auto.delete')}
                      </Button>
                    ) : null}
                  </Space>
                )}
              </span>
            </div>
          ))}
        </div>
      ) : null}
      {useMobileList && <NumberedPaginationBar {...pagination} size="small" />}
      <DataModelFormDrawer
        open={drawerState.open}
        mode={drawerState.mode}
        model={drawerState.model}
        source={
          selectedSource?.capabilities.can_create_data_model
            ? selectedSource
            : null
        }
        compatibleTemplates={compatibleTemplatesQuery.data ?? []}
        templatesLoading={compatibleTemplatesQuery.isLoading}
        templatesError={
          compatibleTemplatesQuery.error instanceof Error
            ? compatibleTemplatesQuery.error.message
            : null
        }
        saving={saving}
        onClose={() =>
          setDrawerState({ open: false, mode: 'create', model: null })
        }
        onCreate={onCreateModel}
        onUpdate={onUpdateModel}
      />
      <Modal
        title={i18nText('settings', 'auto.confirm_deletion_data_table')}
        open={Boolean(deleteTarget)}
        okText={i18nText('settings', 'auto.confirm')}
        okType="danger"
        cancelText={i18nText('settings', 'auto.cancel')}
        okButtonProps={{ 'aria-label': i18nText('settings', 'auto.confirm'), disabled: !can('delete_model') }}
        onCancel={() => setDeleteTarget(null)}
        onOk={() => {
          if (deleteTarget && can('delete_model')) {
            onDeleteModel(deleteTarget);
          }
          setDeleteTarget(null);
        }}
      >
        {deleteTarget
          ? i18nText(
              'settings',
              'auto.sure_want_delete_data_table_operation_delete_run_table_field',
              { value1: deleteTarget.title, value2: deleteTarget.code }
            )
          : null}
      </Modal>
    </Flex>
  );
}
