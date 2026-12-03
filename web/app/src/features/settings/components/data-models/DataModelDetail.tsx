import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useId, useState } from 'react';

import { Alert, Button, Descriptions, Flex, Form, Input, Popconfirm, Space, Switch, Table, Tabs, Tag, Typography } from 'antd';
import type { ColumnsType } from 'antd/es/table';
import LockOutlined from '@ant-design/icons/es/icons/LockOutlined';
import EditOutlined from '@ant-design/icons/es/icons/EditOutlined';

import type {
  CreateSettingsDataModelFieldInput,
  SettingsDataModel,
  SettingsDataModelAdvisorFinding,
  SettingsDataModelField,
  SettingsDataModelScopeGrant,
  UpdateSettingsDataModelFieldInput,
  UpdateSettingsDataModelInput
} from '../../api/data-models';
import { DataModelAdvisorTab } from './DataModelAdvisorTab';
import { DataModelApiTab } from './DataModelApiTab';
import { DataModelFieldDrawer } from './DataModelFieldDrawer';
import { DataModelDetailDrawer } from './DataModelDetailDrawer';
import { CollapseShell } from '../../../../shared/ui/collapse-shell/CollapseShell';
import { DataModelPermissionsTab } from './DataModelPermissionsTab';
import { i18nText } from '../../../../shared/i18n/text';

function getFieldKindTag(kind: string) {
  let color = 'default';

  const k = kind.toLowerCase();
  if (k.includes('string') || k.includes('text') || k.includes('varchar')) {
    color = 'blue';
  } else if (
    k.includes('int') ||
    k.includes('float') ||
    k.includes('number') ||
    k.includes('decimal')
  ) {
    color = 'cyan';
  } else if (k.includes('bool')) {
    color = 'purple';
  } else if (k.includes('date') || k.includes('time')) {
    color = 'orange';
  } else if (k.includes('relation') || k.includes('ref')) {
    color = 'magenta';
  } else if (k.includes('json')) {
    color = 'geekblue';
  }

  return (
    <Tag
      color={color}
      style={{ borderRadius: 6, margin: 0, textTransform: 'capitalize' }}
    >
      {kind}
    </Tag>
  );
}

export function DataModelDetail({
  model,
  grants,
  grantsLoading,
  grantsSaving,
  advisorFindings,
  advisorLoading,
  modelSaving,
  modelSaveError,
  fieldSaving,
  onClose,
  onUpdateModel,
  onCreateField,
  onUpdateField,
  onDeleteField,
  onSaveGrant
}: {
  model: SettingsDataModel;
  grants: SettingsDataModelScopeGrant[];
  grantsLoading: boolean;
  grantsSaving: boolean;
  advisorFindings: SettingsDataModelAdvisorFinding[];
  advisorLoading: boolean;
  modelSaving: boolean;
  modelSaveError: string | null;
  fieldSaving: boolean;
  onClose: () => void;
  onUpdateModel: (input: UpdateSettingsDataModelInput) => void;
  onCreateField: (input: CreateSettingsDataModelFieldInput) => void;
  onUpdateField: (
    field: SettingsDataModelField,
    input: UpdateSettingsDataModelFieldInput
  ) => void;
  onDeleteField: (field: SettingsDataModelField) => void;
  onSaveGrant: Parameters<typeof DataModelPermissionsTab>[0]['onSave'];
}) {
  const can = useConsoleOperationAccess();
  const canUpdateModel = can('model_definitions.update');
  const metadataFormId = useId();
  const [initialStatus] = useState(model.status);
  const [activeTab, setActiveTab] = useState('fields');
  const [fieldDrawerState, setFieldDrawerState] = useState<
    | { open: false; mode: 'create'; field: null }
    | { open: true; mode: 'create'; field: null }
    | { open: true; mode: 'edit'; field: SettingsDataModelField }
  >({ open: false, mode: 'create', field: null });

  const fieldColumns: ColumnsType<SettingsDataModelField> = [
    {
      title: i18nText('settings', 'auto.field_title'),
      dataIndex: 'title',
      key: 'title',
      render: (value: string, field) => {
        const canUpdatePresentation =
          field.capabilities.can_update_presentation_metadata;
        return (
          <Space orientation="vertical" size={2}>
            <Space size={8}>
              <button
                type="button"
                className={`data-model-panel__field-title-btn ${canUpdatePresentation ? '' : 'disabled'}`}
                onClick={() =>
                  setFieldDrawerState({ open: true, mode: 'edit', field })
                }
              >
                <Typography.Text
                  strong={canUpdatePresentation}
                  style={{
                    color: canUpdatePresentation
                      ? 'var(--brand-primary)'
                      : 'var(--ant-color-text-secondary)'
                  }}
                >
                  {value}
                </Typography.Text>
              </button>
              {!canUpdatePresentation && (
                <Tag
                  style={{ borderRadius: 6, margin: 0, fontSize: 'var(--ant-font-size-sm, 12px)' }}
                  icon={<LockOutlined style={{ fontSize: 'var(--ant-font-size-sm, 12px)' }} />}
                >
                  {i18nText('settings', 'auto.read_only')}
                </Tag>
              )}
            </Space>
          </Space>
        );
      }
    },
    {
      title: i18nText('settings', 'auto.description'),
      dataIndex: 'description',
      key: 'description',
      render: (value: string | null) =>
        value ? (
          <Typography.Text type="secondary">{value}</Typography.Text>
        ) : (
          <span style={{ color: 'var(--text-tertiary)' }}>-</span>
        )
    },
    {
      title: 'Code',
      dataIndex: 'code',
      key: 'code',
      render: (value: string) => (
        <code className="data-model-panel__code-badge">{value}</code>
      )
    },
    {
      title: i18nText('settings', 'auto.kind'),
      dataIndex: 'field_kind',
      key: 'field_kind',
      render: (value: string) => getFieldKindTag(value)
    },
    {
      title: i18nText('settings', 'auto.required'),
      dataIndex: 'is_required',
      key: 'is_required',
      width: 80,
      render: (value: boolean) =>
        value ? (
          <Tag color="error" style={{ borderRadius: 4, margin: 0 }}>
            {i18nText('settings', 'auto.required')}
          </Tag>
        ) : (
          <span style={{ color: 'var(--text-tertiary)' }}>-</span>
        )
    },
    {
      title: i18nText('settings', 'auto.only'),
      dataIndex: 'is_unique',
      key: 'is_unique',
      width: 80,
      render: (value: boolean) =>
        value ? (
          <Tag color="warning" style={{ borderRadius: 4, margin: 0 }}>
            {i18nText('settings', 'auto.only')}
          </Tag>
        ) : (
          <span style={{ color: 'var(--text-tertiary)' }}>-</span>
        )
    },
    {
      title: i18nText('settings', 'auto.operation'),
      key: 'actions',
      width: 128,
      render: (_, field) => {
        const deleteDisabled =
          fieldSaving || !can('model_fields.delete') || !field.capabilities.can_delete;
        const deleteLabel = i18nText('settings', 'auto.delete');
        return (
          <Space>
            <Button
              type="link"
              size="small"
              icon={<EditOutlined aria-hidden="true" />}
              style={{ padding: 0 }}
              onClick={() =>
                setFieldDrawerState({ open: true, mode: 'edit', field })
              }
            >
              {i18nText('settings', can('model_fields.update') && field.capabilities.can_update_presentation_metadata ? 'auto.edit' : 'auto.view')}
            </Button>
            <Popconfirm
              disabled={deleteDisabled}
              title={i18nText('settings', 'auto.confirm_field_deletion')}
              description={i18nText(
                'settings',
                'auto.sure_want_delete_field_operation_changes_data_structure_synchronously',
                { value1: field.title, value2: field.code }
              )}
              okText={deleteLabel}
              cancelText={i18nText('settings', 'auto.cancel')}
              okButtonProps={{ danger: true, disabled: deleteDisabled, 'aria-label': deleteLabel }}
              onConfirm={() => onDeleteField(field)}
            >
              <Button type="link" size="small" danger disabled={deleteDisabled} style={{ padding: 0 }} aria-label={deleteLabel}>
                {deleteLabel}
              </Button>
            </Popconfirm>
          </Space>
        );
      }
    }
  ];

  const relationFields = model.fields.filter(
    (field) => field.relation_target_model_id
  );
  const summaryItems = [
    { key: 'code', label: 'Code', children: model.code },
    {
      key: 'source',
      label: i18nText('settings', 'auto.source'),
      children: model.source_kind === 'main_source'
        ? i18nText('settings', 'auto.built_in_data_source')
        : i18nText('settings', 'auto.external_data_source')
    },
    {
      key: 'template_summary',
      label: i18nText('settings', 'auto.classification_table_type'),
      children: model.template_summary ?? '-'
    },
    {
      key: 'runtime_availability',
      label: i18nText('settings', 'auto.runtime_availability'),
      children: model.runtime_availability
    },
    ...(model.source_kind === 'main_source'
      ? [
          {
            key: 'table',
            label: i18nText('settings', 'auto.physical_table'),
            children: model.physical_table_name
          }
        ]
      : [
          {
            key: 'data_source_id',
            label: i18nText('settings', 'auto.data_source'),
            children: model.data_source_id ?? '-'
          },
          {
            key: 'external_resource_key',
            label: i18nText('settings', 'auto.external_resource_key'),
            children: model.external_resource_key ?? '-'
          }
        ])
  ];

  return (
    <DataModelDetailDrawer
      title={
        canUpdateModel
          ? i18nText('settings', 'auto.edit_item', { value1: model.title })
          : `${i18nText('settings', 'auto.view')} ${model.title}`
      }
      onClose={() => {
        if (!modelSaving) onClose();
      }}
      footer={
        <Flex justify="flex-end" wrap="wrap" gap={8}>
          <Button disabled={modelSaving} onClick={onClose} aria-label={i18nText('settings', 'auto.cancel')}>
            {i18nText('settings', 'auto.cancel')}
          </Button>
          {activeTab === 'fields' && (
            <Button
              color="default"
              variant="filled"
              disabled={!can('model_fields.create') || !model.capabilities.can_add_user_field}
              onClick={() => setFieldDrawerState({ open: true, mode: 'create', field: null })}
            >
              {i18nText('settings', 'auto.add_new_field')}
            </Button>
          )}
          {canUpdateModel && (
            <Button type="primary" htmlType="submit" form={metadataFormId} loading={modelSaving} aria-label={i18nText('settings', 'auto.save')}>
              {i18nText('settings', 'auto.save')}
            </Button>
          )}
        </Flex>
      }
    >
      <section
        className="data-model-panel__detail"
        aria-label={i18nText('settings', 'auto.data_model_details')}
      >
        <Form<{ title: string; description: string; apiOpen: boolean }>
          id={metadataFormId}
          name={metadataFormId}
          layout="vertical"
          disabled={!canUpdateModel || modelSaving}
          initialValues={{
            title: model.title,
            description: model.description ?? '',
            apiOpen: initialStatus === 'published'
          }}
          onFinish={({ title, description, apiOpen }) => {
            if (!canUpdateModel || modelSaving) return;
            onUpdateModel({
              title: title.trim(),
              description: description.trim() || null,
              status: apiOpen ? 'published' : initialStatus === 'published' ? 'draft' : initialStatus
            });
          }}
        >
          <Flex gap={16}>
            <Form.Item
              name="title"
              label={i18nText('settings', 'auto.title')}
              rules={[{ required: true, whitespace: true }]}
              style={{ flex: '1 1 0', minWidth: 0 }}
            >
              <Input />
            </Form.Item>
            <Form.Item
              name="apiOpen"
              label={i18nText('settings', 'auto.open_api')}
              valuePropName="checked"
            >
              <Switch />
            </Form.Item>
          </Flex>
          <Form.Item name="description" label={i18nText('settings', 'auto.description')}>
            <Input.TextArea autoSize={{ minRows: 2, maxRows: 5 }} />
          </Form.Item>
        </Form>
        {modelSaveError && <Alert type="error" showIcon title={modelSaveError} />}
        <CollapseShell
          variant="compact"
          items={[
            {
              key: 'technical-details',
              header: i18nText('settings', 'auto.more'),
              children: (
                <Descriptions
                  className="data-model-panel__detail-summary"
                  data-testid="data-model-detail-summary"
                  size="small"
                  column={{ xs: 1, sm: 2 }}
                  items={summaryItems}
                />
              )
            }
          ]}
        />

        <Tabs
          activeKey={activeTab}
          onChange={setActiveTab}
          items={[
            {
              key: 'fields',
              label: i18nText('settings', 'auto.field'),
              children: (
                <Flex vertical gap={12}>
                  <Table
                    rowKey="id"
                    size="small"
                    columns={fieldColumns}
                    dataSource={model.fields}
                    pagination={false}
                    scroll={{ x: 'max-content' }}
                  />
                  <DataModelFieldDrawer
                    open={fieldDrawerState.open}
                    mode={fieldDrawerState.mode}
                    field={fieldDrawerState.field}
                    isExternalModel={model.source_kind === 'external_source'}
                    dataSourceId={model.data_source_id ?? 'main'}
                    saving={fieldSaving}
                    onClose={() =>
                      setFieldDrawerState({
                        open: false,
                        mode: 'create',
                        field: null
                      })
                    }
                    onCreate={onCreateField}
                    onUpdate={onUpdateField}
                    onDelete={onDeleteField}
                  />
                </Flex>
              )
            },
            {
              key: 'relations',
              label: i18nText('settings', 'auto.relationship'),
              children: (
                <Table
                  rowKey="id"
                  size="small"
                  columns={[
                    {
                      title: i18nText('settings', 'auto.field'),
                      dataIndex: 'title',
                      key: 'title'
                    },
                    {
                      title: i18nText('settings', 'auto.target_model'),
                      dataIndex: 'relation_target_model_id',
                      key: 'relation_target_model_id'
                    }
                  ]}
                  dataSource={relationFields}
                  pagination={false}
                />
              )
            },
            {
              key: 'permissions',
              label: i18nText('settings', 'auto.permissions_alt'),
              children: (
                <DataModelPermissionsTab
                  grants={grants}
                  loading={grantsLoading}
                  saving={grantsSaving}
                  onSave={onSaveGrant}
                />
              )
            },
            {
              key: 'api',
              label: 'API',
              children: (
                <DataModelApiTab
                  model={model}
                  saving={fieldSaving}
                  onUpdateApiRequired={(field, apiRequired) =>
                    onUpdateField(field, {
                      title: field.title,
                      description: field.description,
                      is_required: field.is_required,
                      api_required: apiRequired,
                      is_unique: field.is_unique,
                      default_value: field.default_value,
                      display_interface: field.display_interface,
                      display_options: field.display_options,
                      relation_options: field.relation_options
                    })
                  }
                />
              )
            },
            {
              key: 'advisor',
              label: i18nText('settings', 'auto.risk_warnings'),
              children: (
                <DataModelAdvisorTab
                  findings={advisorFindings}
                  loading={advisorLoading}
                />
              )
            }
          ]}
        />
      </section>
    </DataModelDetailDrawer>
  );
}
