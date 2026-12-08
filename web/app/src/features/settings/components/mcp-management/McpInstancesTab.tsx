import type { ConsoleMcpInstance, ConsoleMcpToolSummary } from '@1flowbase/api-client';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useAuthStore } from '../../../../state/auth-store';
import FolderOutlined from '@ant-design/icons/es/icons/FolderOutlined';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import SaveOutlined from '@ant-design/icons/es/icons/SaveOutlined';
import { lazy, Suspense, useEffect } from 'react';

import {
  Alert,
  Button,
  Descriptions,
  Flex,
  Form,
  Input,
  Select,
  Space,
  Switch,
  Spin,
  Tag,
  Typography
} from 'antd';

import { McpClientConfigurationModal } from './McpClientConfigurationModal';
import { McpInstanceTable } from './McpInstancesTab/McpInstanceTable';
import { McpDirectoryTree } from './McpInstancesTab/McpDirectoryTree';
import {
  McpCopyInstanceModal,
  McpDiscardDirectoryChangesModal,
  McpInstanceEditorModal
} from './McpInstancesTab/McpInstanceModals';

import {
  fetchSettingsMcpInstancesPage,
  fetchSettingsMcpToolsPage,
  settingsMcpToolsQueryKey,
  invalidateSettingsMcpInstancesAndTools,
  settingsMcpInstancesQueryKey
} from '../../api/mcp-management';

import { ensureApplicationNamespaces } from '../../../../shared/i18n/app-i18n';
import { i18nText } from '../../../../shared/i18n/text';
import { FixedHeightModal } from '../../../../shared/ui/fixed-height-modal/FixedHeightModal';
import {
  buildMcpChildGroupPath,
  nextMcpDirectoryExpandedKeys,
  normalizeMcpDirectoryPath
} from './mcp-management-view-model';

import { McpBundleExportModal } from './bundle/McpBundleExportModal';
import { McpBundleImportFlow } from './bundle/McpBundleImportFlow';

import type { McpTablePagination } from './mcp-management-state';
import { DirectoryReadError } from './McpInstancesTab/DirectoryReadError';
import { DirectoryPagedSelect } from './McpInstancesTab/DirectoryPagedSelect';
import { useMcpDirectoryEditor } from './McpInstancesTab/use-mcp-directory-editor';
import { useMcpInstanceActions } from './McpInstancesTab/use-mcp-instance-actions';

const McpInstanceDiscoveryPolicyModal = lazy(() =>
  Promise.all([
    import('./McpInstanceDiscoveryPolicyModal'),
    ensureApplicationNamespaces(['agentFlow'])
  ]).then(([{ McpInstanceDiscoveryPolicyModal }]) => ({
    default: McpInstanceDiscoveryPolicyModal
  }))
);

const EMPTY_INSTANCES: never[] = [];

export function McpInstancesTab({ page, pageSize, setPosition }: McpTablePagination) {
  const can = useConsoleOperationAccess();
  const csrfToken = useAuthStore((state) => state.csrfToken ?? '');
  const queryClient = useQueryClient();
  const instancesQuery = useQuery({
    queryKey: [...settingsMcpInstancesQueryKey, 'page', { page, page_size: pageSize }],
    queryFn: () =>
      fetchSettingsMcpInstancesPage({ page, page_size: pageSize })
  });
  const instances = instancesQuery.data?.items ?? EMPTY_INSTANCES;
  const totalInstances = instancesQuery.data?.total ?? 0;

  useEffect(() => {
    if (!instancesQuery.data) return;
    const maxPage = Math.max(1, Math.ceil(totalInstances / pageSize));
    if (page > maxPage) {
      setPosition({ page: maxPage, pageSize });
    }
  }, [instancesQuery.data, page, pageSize, setPosition, totalInstances]);

  const directory = useMcpDirectoryEditor();
  const {
    groupForm,
    bindingForm,
    watchedGroupPath,
    watchedToolId,
    watchedDisplayName,
    watchedGroupDescriptionShort,
    parentGroupPath,
    directoryEditorIntent,
    directoryDraftActive,
    directoryDraftVersion,
    expandedDirectoryKeys,
    setExpandedDirectoryKeys,
    discardDirectoryChangesOpen,
    setDiscardDirectoryChangesOpen,
    pendingDirectorySessionChangeRef,
    editingInstance,
    editingBinding,
    instanceModalOpen,
    directoryModalOpen,
    directoryEditorMode,
    selectedDirectoryKey,
    setEditingInstance,
    setInstanceModalOpen,
    selectedInstance,
    selectedTool,
    canReadTools,
    setPickedTool,
    boundToolsQuery,
    bindingOptions,
    treeData,
    handleTreeDrop,
    applyBindingSelection,
    requestDirectorySessionChange,
    closeDirectoryModal,
    groupCreationPathPrefix,
    groupCreationPath,
    startChildGroupCreation,
    startToolMount,
    openDirectory,
    changeDirectoryInstance,
    selectDirectoryNode,
    editCurrentNode,
    cancelNodeEdit,
    saveGroup,
    saveBinding,
    deleteGroup,
    deleteBinding,
    nodeEditing,
    canEditNode,
    directoryHasChanges,
    directoryLoading,
    directoryError,
    directorySnapshot,
    saveDirectoryMutation
  } = directory;
  const {
    exportDefaults,
    instanceForm,
    copyInstanceForm,
    discoveryPolicyInstance,
    setDiscoveryPolicyInstance,
    clientConfigurationInstance,
    setClientConfigurationInstance,
    copyingInstance,
    setCopyingInstance,
    bundleExportInstance,
    setBundleExportInstance,
    exportingInstanceBundle,
    restoreSource,
    setRestoreSource,
    saveInstanceMutation,
    deleteInstanceMutation,
    copyInstanceMutation,
    handleExportInstanceBundle
  } = useMcpInstanceActions(directory);
  const choosingTool = nodeEditing && directoryEditorMode === 'binding' && !editingBinding;
  const toolMountPath = watchedToolId
    ? buildMcpChildGroupPath(watchedGroupPath, watchedToolId)
    : normalizeMcpDirectoryPath(watchedGroupPath);

  if (instancesQuery.isError) {
    return (
      <Alert
        type="error"
        title={i18nText('settings', 'auto.mcp_load_failed')}
      />
    );
  }

  return (
    <div className="mcp-management__table-tab">
      <McpInstanceTable
        onCreate={() => {
          setEditingInstance(null);
          instanceForm.setFieldsValue({
            instance_id: '',
            name: '',
            description_short: null,
            status: 'draft',
            default_entry_path: '/',
            webmcp_exposure: 'disabled'
          });
          setInstanceModalOpen(true);
        }}
        instances={instances}
        total={totalInstances}
        page={page}
        pageSize={pageSize}
        loading={instancesQuery.isLoading}
        onPageChange={(nextPage, nextSize) => {
          setPosition({ page: nextPage, pageSize: nextSize });
        }}
        onEdit={(record) => {
          setEditingInstance(record);
          instanceForm.setFieldsValue({
            instance_id: record.instance_id,
            name: record.name,
            description_short: record.description_short,
            status: record.status,
            default_entry_path: record.default_entry_path,
            webmcp_exposure: record.webmcp_exposure
          });
          setInstanceModalOpen(true);
        }}
        onOpenDirectory={(record) => void openDirectory(record)}
        onConnect={setClientConfigurationInstance}
        onEditDiscoveryPolicy={setDiscoveryPolicyInstance}
        onCopy={(record) => {
          copyInstanceForm.resetFields();
          setCopyingInstance(record);
        }}
        onExport={setBundleExportInstance}
        onRestoreDefault={(record) => {
          const source = record.managed_by;
          if (!source) return;
          setRestoreSource({
            kind: 'builtin_template',
            templateId: `mcp:${source.organization}/${source.bundle_id}`,
            instanceId: record.instance_id
          });
        }}
        onDelete={(record) =>
          deleteInstanceMutation.mutateAsync(record.instance_id)
        }
      />
      {discoveryPolicyInstance ? (
        <Suspense fallback={null}>
          <McpInstanceDiscoveryPolicyModal
            instance={discoveryPolicyInstance}
            open
            onClose={() => setDiscoveryPolicyInstance(null)}
          />
        </Suspense>
      ) : null}
      <McpClientConfigurationModal
        instance={clientConfigurationInstance}
        onClose={() => setClientConfigurationInstance(null)}
      />
      <McpCopyInstanceModal
        source={copyingInstance}
        form={copyInstanceForm}
        saving={copyInstanceMutation.isPending}
        onClose={() => {
          setCopyingInstance(null);
          copyInstanceForm.resetFields();
        }}
        onSave={(source, values) =>
          copyInstanceMutation.mutate({
            sourceInstanceId: source.instance_id,
            values
          })
        }
      />
      <McpBundleExportModal
        open={Boolean(bundleExportInstance)}
        title={i18nText(
          'settingsMcpManagement',
          'auto.mcp_instance_export_title'
        )}
        okText={i18nText('settingsMcpManagement', 'auto.mcp_instance_export')}
        defaultBundleId={bundleExportInstance?.instance_id ?? ''}
        exportDefaults={exportDefaults.data}
        exporting={exportingInstanceBundle}
        onCancel={() => setBundleExportInstance(null)}
        onExport={handleExportInstanceBundle}
      />
      <McpBundleImportFlow
        mode="restore"
        source={restoreSource}
        csrfToken={csrfToken}
        onClose={() => setRestoreSource(null)}
        onApplied={async () => {
          await invalidateSettingsMcpInstancesAndTools(queryClient);
        }}
      />
      {directoryModalOpen && selectedInstance ? (
        <FixedHeightModal
          open
          className="mcp-management__directory-fixed-modal"
          width={840}
          footer={
            <Space>
              <Button
                aria-label={i18nText(
                  'settingsMcpManagement',
                  'auto.close_directory_editor'
                )}
                disabled={saveDirectoryMutation.isPending}
                onClick={closeDirectoryModal}
              >
                {i18nText('settings', 'auto.cancel')}
              </Button>
              <Button
                type="primary"
                icon={<SaveOutlined />}
                aria-label={i18nText(
                  'settingsMcpManagement',
                  'auto.save_directory'
                )}
                disabled={
                  !can('mcp.directory.replace') ||
                  !directorySnapshot ||
                  directoryLoading
                }
                loading={saveDirectoryMutation.isPending}
                onClick={() => saveDirectoryMutation.mutate()}
              >
                {i18nText('settings', 'auto.save')}
              </Button>
            </Space>
          }
          title={i18nText('settings', 'auto.directory_editor')}
          scrollBodyClassName="mcp-management__directory-modal"
          onCancel={closeDirectoryModal}
        >
          <div className="mcp-management__directory-layout">
            {/* Left Panel: Tree and select */}
            <div className="mcp-management__directory-tree-panel">
              <div style={{ marginBottom: 12 }}>
                <Typography.Text
                  type="secondary"
                  style={{ display: 'block', marginBottom: 4 }}
                >
                  {i18nText('settings', 'auto.instance_name')}
                </Typography.Text>
                {nodeEditing && can('list_mcp_instances_page') ? (
                  <DirectoryPagedSelect<ConsoleMcpInstance>
                    aria-label={i18nText('settings', 'auto.instance_name')}
                    className="mcp-management__instance-select"
                    value={selectedInstance.instance_id}
                    selected={selectedInstance}
                    disabled={saveDirectoryMutation.isPending}
                    queryKey={settingsMcpInstancesQueryKey}
                    fetchPage={fetchSettingsMcpInstancesPage}
                    getId={(instance) => instance.instance_id}
                    getLabel={(instance) => `${instance.name} (${instance.instance_id})`}
                    onPick={changeDirectoryInstance}
                  />
                ) : (
                  <Typography.Text>
                    {selectedInstance.name} ({selectedInstance.instance_id})
                  </Typography.Text>
                )}
              </div>

              <div className="mcp-management__directory-editor-status">
                <Typography.Text type="secondary">
                  {i18nText('settingsMcpManagement', 'auto.save_status')}
                </Typography.Text>
                <Tag color={directoryHasChanges ? 'orange' : 'green'}>
                  {directoryHasChanges
                    ? i18nText('settingsMcpManagement', 'auto.unsaved')
                    : i18nText('settingsMcpManagement', 'auto.saved')}
                </Tag>
                <Typography.Text strong>
                  {directoryEditorMode === 'group'
                    ? i18nText('settingsMcpManagement', 'auto.group_type')
                    : i18nText('settingsMcpManagement', 'auto.tool_mount_type')}
                </Typography.Text>
              </div>

              <Flex
                className="mcp-management__directory-create-actions"
                gap={8}
                wrap
              >
                <Button
                  icon={<FolderOutlined />}
                  aria-label={i18nText(
                    'settingsMcpManagement',
                    'auto.create_group'
                  )}
                  disabled={
                    !can('mcp.directory.replace') ||
                    !directorySnapshot ||
                    directoryLoading
                  }
                  onClick={() =>
                    requestDirectorySessionChange(() =>
                      startChildGroupCreation()
                    )
                  }
                >
                  {i18nText('settingsMcpManagement', 'auto.create_group')}
                </Button>
                <Button
                  icon={<PlusOutlined />}
                  aria-label={i18nText(
                    'settingsMcpManagement',
                    'auto.mount_tool'
                  )}
                  disabled={
                    !can('mcp.directory.replace') ||
                    !canReadTools ||
                    !directorySnapshot ||
                    directoryLoading
                  }
                  onClick={() =>
                    requestDirectorySessionChange(() => startToolMount())
                  }
                >
                  {i18nText('settingsMcpManagement', 'auto.mount_tool')}
                </Button>
              </Flex>

              {!canReadTools && (can('mcp.directory.replace') || Boolean(directorySnapshot?.bindings.length)) ? (
                <Alert
                  type="warning"
                  title={i18nText('settingsMcpManagement', 'auto.directory_tools_permission')}
                />
              ) : canReadTools && boundToolsQuery.isError ? (
                <DirectoryReadError error={boundToolsQuery.error} retry={() => void boundToolsQuery.refetch()} />
              ) : null}
              <McpDirectoryTree
                key={`${directoryEditorMode}:${
                  directoryDraftActive ? directoryDraftVersion : 'stable'
                }`}
                expandedKeys={expandedDirectoryKeys}
                selectedKey={selectedDirectoryKey}
                treeData={treeData}
                onExpand={(changedKey, expanded) =>
                  setExpandedDirectoryKeys((currentKeys) =>
                    nextMcpDirectoryExpandedKeys(
                      currentKeys,
                      changedKey,
                      expanded
                    )
                  )
                }
                onSelect={(key) => {
                  if (!key.includes('__draft__'))
                    requestDirectorySessionChange(() =>
                      selectDirectoryNode(key)
                    );
                }}
                onDrop={handleTreeDrop}
                onEditGroup={(path) =>
                  requestDirectorySessionChange(() => {
                    selectDirectoryNode(`group:${path}`);
                    editCurrentNode();
                  })
                }
                onEditBinding={(id) =>
                  requestDirectorySessionChange(() => {
                    applyBindingSelection(id);
                    editCurrentNode();
                  })
                }
                onDeleteGroup={deleteGroup}
                onDeleteBinding={deleteBinding}
              />
            </div>

            <div className="mcp-management__directory-form-panel">
              {directoryLoading ? <Spin /> : null}
              {directoryError ? (
                <Alert type="error" title={directoryError} />
              ) : null}
              <div className="mcp-management__directory-form-header">
                <div>
                  <Typography.Title
                    level={5}
                    className="mcp-management__directory-form-title"
                  >
                    {nodeEditing
                      ? directoryEditorIntent === 'create'
                        ? directoryEditorMode === 'group'
                          ? i18nText(
                              'settingsMcpManagement',
                              'auto.create_group'
                            )
                          : i18nText(
                              'settingsMcpManagement',
                              'auto.create_tool_mount'
                            )
                        : directoryEditorMode === 'group'
                          ? i18nText('settingsMcpManagement', 'auto.edit_group')
                          : i18nText(
                              'settingsMcpManagement',
                              'auto.edit_tool_mount'
                            )
                      : directoryEditorMode === 'group'
                        ? i18nText('settingsMcpManagement', 'auto.group_type')
                        : i18nText(
                            'settingsMcpManagement',
                            'auto.tool_mount_type'
                          )}
                  </Typography.Title>
                  {directoryEditorMode === 'group' ? (
                    <Typography.Text type="secondary">
                      {groupForm.getFieldValue('path')}
                    </Typography.Text>
                  ) : null}
                </div>
                <Space>
                  {nodeEditing ? (
                    <>
                      <Button
                        aria-label={i18nText(
                          'settingsMcpManagement',
                          'auto.cancel_node_edit'
                        )}
                        onClick={cancelNodeEdit}
                      >
                        {i18nText('settings', 'auto.cancel')}
                      </Button>
                      <Button
                        type="primary"
                        aria-label={i18nText(
                          'settingsMcpManagement',
                          'auto.save_node'
                        )}
                        disabled={
                          !can('mcp.directory.replace') || directoryLoading || (choosingTool && !canReadTools)
                        }
                        onClick={() =>
                          directoryEditorMode === 'group'
                            ? groupForm.submit()
                            : bindingForm.submit()
                        }
                      >
                        {i18nText('settings', 'auto.save')}
                      </Button>
                    </>
                  ) : canEditNode ? (
                    <Button
                      type="text"
                      aria-label={i18nText(
                        'settingsMcpManagement',
                        'auto.edit_node'
                      )}
                      disabled={
                        !can('mcp.directory.replace') || directoryLoading
                      }
                      onClick={editCurrentNode}
                    >
                      {i18nText('settings', 'auto.edit')}
                    </Button>
                  ) : null}
                </Space>
              </div>
              <div hidden={directoryEditorMode !== 'group'}>
                <Form
                  disabled={!nodeEditing || !can('mcp.directory.replace')}
                  form={groupForm}
                  layout="vertical"
                  className="mcp-management__directory-form"
                  initialValues={{
                    instance_id: selectedInstance.instance_id,
                    path: '/',
                    enabled: true,
                    sort_order: 0
                  }}
                  onFinish={saveGroup}
                >
                  {parentGroupPath && nodeEditing ? (
                    <Typography.Paragraph type="secondary">
                      {i18nText(
                        'settingsMcpManagement',
                        'auto.parent_group_prefix'
                      )}{' '}
                      {parentGroupPath}
                    </Typography.Paragraph>
                  ) : null}
                  <Form.Item
                    name="instance_id"
                    hidden
                    rules={[{ required: true }]}
                  >
                    <Input />
                  </Form.Item>
                  <Form.Item name="path" hidden>
                    <Input />
                  </Form.Item>
                  {nodeEditing && directoryEditorIntent === 'create' && (
                    <>
                      <Form.Item
                        label={i18nText(
                          'settingsMcpManagement',
                          'auto.directory_path'
                        )}
                      >
                        <Space.Compact block>
                          <Input
                            aria-label={i18nText(
                              'settingsMcpManagement',
                              'auto.parent_group_prefix'
                            )}
                            readOnly
                            title={groupCreationPathPrefix()}
                            value={groupCreationPathPrefix()}
                            style={{ width: '45%' }}
                          />
                          <Form.Item
                            name="path_segment"
                            noStyle
                            rules={[
                              { required: true, whitespace: true },
                              {
                                validator: (_, value) => {
                                  const pathSegment = String(
                                    value ?? ''
                                  ).trim();
                                  const path = groupCreationPath(pathSegment);
                                  return /^[A-Za-z0-9_-]+$/.test(pathSegment) &&
                                    path.length <= 255
                                    ? Promise.resolve()
                                    : Promise.reject(
                                        new Error(
                                          i18nText(
                                            'settingsMcpManagement',
                                            'auto.group_path_segment_invalid'
                                          )
                                        )
                                      );
                                }
                              }
                            ]}
                          >
                            <Input
                              aria-label={i18nText(
                                'settingsMcpManagement',
                                'auto.directory_path'
                              )}
                              onChange={(event) =>
                                groupForm.setFieldValue(
                                  'path',
                                  groupCreationPath(event.target.value)
                                )
                              }
                            />
                          </Form.Item>
                        </Space.Compact>
                      </Form.Item>
                    </>
                  )}
                  {nodeEditing ? (
                    <>
                      <Form.Item
                        name="display_name"
                        label={i18nText(
                          'settingsMcpManagement',
                          'auto.display_name'
                        )}
                        rules={[{ max: 255 }]}
                      >
                        <Input />
                      </Form.Item>
                      <Form.Item
                        name="description_short"
                        label={i18nText(
                          'settingsMcpManagement',
                          'auto.group_description_short'
                        )}
                      >
                        <Input />
                      </Form.Item>
                    </>
                  ) : (
                    <Descriptions
                      column={1}
                      layout="vertical"
                      size="small"
                      className="mcp-management__tool-details"
                      items={[
                        {
                          key: 'display_name',
                          label: i18nText(
                            'settingsMcpManagement',
                            'auto.display_name'
                          ),
                          children: watchedDisplayName || '-'
                        },
                        {
                          key: 'description_short',
                          label: i18nText(
                            'settingsMcpManagement',
                            'auto.group_description_short'
                          ),
                          children: (
                            <span className="mcp-management__tool-description">
                              {watchedGroupDescriptionShort || '-'}
                            </span>
                          )
                        }
                      ]}
                    />
                  )}
                  <Form.Item
                    name="enabled"
                    label={i18nText('settingsMcpManagement', 'auto.enabled')}
                    valuePropName="checked"
                  >
                    <Switch />
                  </Form.Item>
                  <Form.Item name="sort_order" hidden>
                    <Input />
                  </Form.Item>
                </Form>
              </div>
              <div hidden={directoryEditorMode !== 'binding'}>
                <Form
                  disabled={!nodeEditing || !can('mcp.directory.replace')}
                  form={bindingForm}
                  layout="vertical"
                  className="mcp-management__directory-form"
                  initialValues={{
                    instance_id: selectedInstance.instance_id,
                    group_path: '/',
                    visible: true,
                    sort_order: 0
                  }}
                  onFinish={saveBinding}
                >
                  {editingBinding ? (
                    <Form.Item
                      label={i18nText(
                        'settingsMcpManagement',
                        'auto.tool_mount_type'
                      )}
                    >
                      {nodeEditing ? (
                        <Select
                          aria-label={i18nText(
                            'settings',
                            'auto.edit_tool_binding'
                          )}
                          optionFilterProp="label"
                          options={bindingOptions}
                          showSearch
                          value={editingBinding.id}
                          onChange={(id) =>
                            requestDirectorySessionChange(() => {
                              applyBindingSelection(id);
                              editCurrentNode();
                            })
                          }
                        />
                      ) : (
                        <Typography.Text>
                          {editingBinding.tool_id}
                        </Typography.Text>
                      )}
                    </Form.Item>
                  ) : null}
                  <Form.Item
                    name="instance_id"
                    hidden
                    rules={[{ required: true }]}
                  >
                    <Input />
                  </Form.Item>
                  <Form.Item
                    name="group_path"
                    hidden
                    rules={[{ required: true }]}
                  >
                    <Input />
                  </Form.Item>
                  <Form.Item label={i18nText('settings', 'auto.mount_path')}>
                    <div
                      aria-label={i18nText('settings', 'auto.mount_path')}
                      role="group"
                    >
                      <Typography.Text
                        className="mcp-management__mount-path"
                        copyable={
                          watchedToolId
                            ? {
                                text: toolMountPath,
                                tooltips: [
                                  i18nText(
                                    'settingsMcpManagement',
                                    'auto.copy_mount_path'
                                  ),
                                  false
                                ]
                              }
                            : false
                        }
                      >
                        {toolMountPath}
                      </Typography.Text>
                    </div>
                  </Form.Item>
                  <Form.Item
                    name="tool_id"
                    hidden={!choosingTool || !canReadTools}
                    label={i18nText(
                      'settingsMcpManagement',
                      'auto.select_tool'
                    )}
                    rules={[{ required: true }]}
                  >
                    {choosingTool && canReadTools ? (
                      <DirectoryPagedSelect<ConsoleMcpToolSummary>
                        selected={selectedTool}
                        queryKey={settingsMcpToolsQueryKey}
                        fetchPage={fetchSettingsMcpToolsPage}
                        getId={(tool) => tool.tool_id}
                        getLabel={(tool) => tool.name}
                        onPick={setPickedTool}
                      />
                    ) : <Input hidden />}
                  </Form.Item>
                  {selectedTool ? (
                    <Descriptions
                      className="mcp-management__tool-details"
                      column={1}
                      layout="vertical"
                      size="small"
                      items={[
                        {
                          key: 'name',
                          label: i18nText('settings', 'auto.name'),
                          children: selectedTool.name
                        },
                        {
                          key: 'tool_id',
                          label: 'tool_id',
                          children: selectedTool.tool_id
                        },
                        {
                          key: 'short_description',
                          label: i18nText('settings', 'auto.description'),
                          children: (
                            <span className="mcp-management__tool-description">
                              {selectedTool.short_description?.trim() || '-'}
                            </span>
                          )
                        }
                      ]}
                    />
                  ) : null}
                  <Form.Item
                    name="visible"
                    label={i18nText('settingsMcpManagement', 'auto.visible')}
                    valuePropName="checked"
                  >
                    <Switch />
                  </Form.Item>
                  <Form.Item name="sort_order" hidden>
                    <Input />
                  </Form.Item>
                </Form>
              </div>
            </div>
          </div>
        </FixedHeightModal>
      ) : null}
      <McpDiscardDirectoryChangesModal
        open={discardDirectoryChangesOpen}
        onContinueEditing={() => {
          pendingDirectorySessionChangeRef.current = null;
          setDiscardDirectoryChangesOpen(false);
        }}
        onDiscard={() => {
          const changeSession = pendingDirectorySessionChangeRef.current;
          pendingDirectorySessionChangeRef.current = null;
          setDiscardDirectoryChangesOpen(false);
          changeSession?.();
        }}
      />
      <McpInstanceEditorModal
        open={instanceModalOpen}
        instance={editingInstance}
        form={instanceForm}
        saving={saveInstanceMutation.isPending}
        onClose={() => setInstanceModalOpen(false)}
        onSave={(values) => saveInstanceMutation.mutate(values)}
      />
    </div>
  );
}
