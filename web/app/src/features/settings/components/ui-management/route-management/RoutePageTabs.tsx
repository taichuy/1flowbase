import { useConsoleOperationAccess } from '../../../../../state/console-operation-access';
import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import {
  Alert,
  Button,
  Empty,
  Form,
  Input,
  Modal,
  Dropdown,
  Space,
  Spin,
  Tag,
  Tooltip
} from 'antd';
import MoreOutlined from '@ant-design/icons/es/icons/MoreOutlined';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import EditOutlined from '@ant-design/icons/es/icons/EditOutlined';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import ArrowUpOutlined from '@ant-design/icons/es/icons/ArrowUpOutlined';
import ArrowDownOutlined from '@ant-design/icons/es/icons/ArrowDownOutlined';
import { useTranslation } from 'react-i18next';
import {
  fetchFrontstagePageTabs,
  frontstagePageTabsQueryKey,
  type FrontstagePageTab
} from '../../../../frontstage/api/page-tabs';
import {
  createTabRankUpdates,
  nextRank
} from '../../../../frontstage/lib/page-tab-order';
import { useRouteManagementMutation } from '../../../api/ui-management/route-management';

export function RoutePageTabs({
  workspaceId,
  pageId,
  presentation
}: {
  workspaceId: string;
  pageId: string;
  editable?: boolean;
  presentation: 'single' | 'tabs';
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settingsUiManagement');
  const query = useQuery({
    queryKey: frontstagePageTabsQueryKey(workspaceId, pageId),
    queryFn: () => fetchFrontstagePageTabs(workspaceId, pageId),
    retry: false
  });
  const mutation = useRouteManagementMutation(workspaceId);
  const [editor, setEditor] = useState<FrontstagePageTab | 'new' | null>(null);
  const [form] = Form.useForm<{ title: string; route_segment: string }>();
  const tabs = query.data ?? [];
  const pending = mutation.isPending;
  const canEdit = can('frontstage.tabs.update');
  const canDelete = can('frontstage.tabs.delete');
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const deleting = tabs.find((tab) => tab.id === deleteId);
  const run = async (action: Parameters<typeof mutation.mutateAsync>[0]) => {
    const operation = action.kind === 'create-tab' ? 'frontstage.tabs.create' : action.kind === 'delete-tab' ? 'frontstage.tabs.delete' : 'frontstage.tabs.update';
    if (!can(operation) || pending) return false;
    try {
      await mutation.mutateAsync(action);
      return true;
    } catch {
      return false;
    }
  };
  const save = async (values: { title: string; route_segment: string }) => {
    if (!editor || (editor === 'new' && presentation !== 'tabs')) return;
    const ok = await run(
      editor === 'new'
        ? {
            kind: 'create-tab',
            pageId,
            input: {
              title: values.title.trim(),
              route_segment: values.route_segment.trim(),
              rank: nextRank(tabs)
            }
          }
        : {
            kind: 'update-tab',
            pageId,
            id: editor.id,
            input: { title: values.title.trim() }
          }
    );
    if (ok) setEditor(null);
  };
  const open = (tab: FrontstagePageTab | 'new') => {
    mutation.reset();
    setEditor(tab);
    form.setFieldsValue({
      title: tab === 'new' ? '' : (tab.title ?? ''),
      route_segment: tab === 'new' ? '' : (tab.route_segment ?? '')
    });
  };
  return (
    <div className="route-page-tabs">
      <div className="route-page-tabs__toolbar">
        <span>{t('routes_tabs_hint')}</span>
        {can('frontstage.tabs.create') ? (
          <Button
            icon={<PlusOutlined />}
            onClick={() => open('new')}
            disabled={pending || presentation !== 'tabs'}
          >
            {t('routes_add_tab')}
          </Button>
        ) : null}
      </div>
      {presentation !== 'tabs' ? (
        <Alert type="info" showIcon title={t('routes_tabs_disabled')} />
      ) : null}
      {mutation.isError && !editor ? (
        <Alert type="error" showIcon title={t('routes_action_failed')} />
      ) : null}
      {query.isPending ? (
        <Spin />
      ) : query.isError ? (
        <Alert
          type="error"
          title={t('routes_load_failed')}
          action={
            <Button onClick={() => void query.refetch()}>
              {t('routes_retry')}
            </Button>
          }
        />
      ) : !tabs.length ? (
        <Empty description={t('routes_tabs_empty')} />
      ) : (
        <div className="route-page-tabs__list">
          {tabs.map((tab, index) => (
            <div className="route-page-tabs__row" key={tab.id}>
              <div className="route-page-tabs__label">
                <strong>{tab.title || t('routes_unnamed_tab')}</strong>
                {tab.is_default ? <Tag>{t('routes_default_tab')}</Tag> : null}
                <span>
                  {tab.route_segment
                    ? `/${tab.route_segment}`
                    : t('routes_default_path')}
                </span>
              </div>
              {canEdit ? (
                <Space size={2}>
                  <Tooltip title={t('routes_rename')}>
                    <Button
                      type="text"
                      icon={<EditOutlined />}
                      aria-label={`${t('routes_rename')} ${tab.title ?? ''}`}
                      disabled={pending}
                      onClick={() => open(tab)}
                    />
                  </Tooltip>
                  <Dropdown
                    trigger={['click']}
                    disabled={pending}
                    menu={{
                      items: [
                        ...([-1, 1] as const).map((step) => {
                          const neighbor = tabs[index + step];
                          return {
                            key: String(step),
                            icon: step < 0 ? <ArrowUpOutlined aria-hidden="true" /> : <ArrowDownOutlined aria-hidden="true" />,
                            label: step < 0 ? t('routes_up') : t('routes_down'),
                            disabled: !neighbor || pending,
                            onClick: () => {
                              if (neighbor) void run({
                                kind: 'reorder-tabs',
                                pageId,
                                updates: createTabRankUpdates(tabs, tab.id, neighbor.id)
                              });
                            }
                          };
                        }),
                        ...(canDelete ? [{
                          key: 'delete',
                          icon: <DeleteOutlined aria-hidden="true" />,
                          label: t('delete'),
                          disabled: pending || tabs.length <= 1,
                          danger: true,
                          onClick: () => setDeleteId(tab.id)
                        }] : [])
                      ]
                    }}
                  >
                    <Button
                      type="text"
                      icon={<MoreOutlined />}
                      aria-label={`${t('routes_more')} ${tab.title ?? ''}`}
                      disabled={pending}
                    />
                  </Dropdown>
                </Space>
              ) : canDelete ? (
                <Button
                  type="text"
                  danger
                  icon={<DeleteOutlined />}
                  aria-label={`${t('delete')} ${tab.title ?? ''}`}
                  disabled={pending || tabs.length <= 1}
                  onClick={() => setDeleteId(tab.id)}
                />
              ) : null}
            </div>
          ))}
        </div>
      )}
      <Modal
        destroyOnHidden
        title={t('routes_delete_tab_confirm')}
        open={Boolean(deleting && canDelete)}
        confirmLoading={pending}
        okButtonProps={{ danger: true, disabled: !canDelete || tabs.length <= 1 }}
        onCancel={() => { if (!pending) setDeleteId(null); }}
        onOk={async () => {
          if (!deleting || tabs.length <= 1 || pending) return;
          await run({ kind: 'delete-tab', pageId, id: deleting.id });
          setDeleteId(null);
        }}
      >
        <strong>{deleting?.title || t('routes_unnamed_tab')}</strong>
        <p>{t('routes_delete_tab_description')}</p>
      </Modal>
      <Modal
        open={Boolean(editor)}
        title={editor === 'new' ? t('routes_add_tab') : t('routes_rename')}
        onCancel={() => {
          if (!pending) setEditor(null);
        }}
        onOk={() => form.submit()}
        okButtonProps={{ disabled: !can(editor === 'new' ? 'frontstage.tabs.create' : 'frontstage.tabs.update') }}
        confirmLoading={pending}
        destroyOnHidden
      >
        {mutation.isError ? (
          <Alert type="error" title={t('routes_action_failed')} />
        ) : null}
        <Form
          name="route-tab-settings"
          form={form}
          layout="vertical"
          onFinish={(values) => void save(values)}
        >
          <Form.Item
            name="title"
            label={t('name')}
            rules={[
              {
                required: true,
                whitespace: true,
                message: t('routes_name_required')
              }
            ]}
          >
            <Input autoFocus />
          </Form.Item>
          {editor === 'new' ? (
            <Form.Item
              name="route_segment"
              label={t('routes_tab_path')}
              rules={[
                {
                  required: true,
                  whitespace: true,
                  message: t('routes_path_required')
                }
              ]}
            >
              <Input prefix="/" />
            </Form.Item>
          ) : null}
        </Form>
      </Modal>
    </div>
  );
}
