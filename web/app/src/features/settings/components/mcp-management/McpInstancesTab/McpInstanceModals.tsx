import { mcpStatusOptions } from '../i18n/enum-labels';
import { useTranslation } from 'react-i18next';
import { useConsoleOperationAccess } from '../../../../../state/console-operation-access';
import type {
  ConsoleMcpInstance,
  SaveConsoleMcpInstanceBody
} from '@1flowbase/api-client';
import {
  Button,
  Form,
  Input,
  Modal,
  Select,
  Space,
  Switch,
  Tooltip,
  Typography
} from 'antd';
import type { FormInstance } from 'antd';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';

import type { CopySettingsMcpInstanceBody } from '../../../api/mcp-management';
import { i18nText } from '../../../../../shared/i18n/text';
import { buildRandomToolIdSeed } from '../mcp-management-view-model';

export function McpDiscardDirectoryChangesModal({
  open,
  onContinueEditing,
  onDiscard
}: {
  open: boolean;
  onContinueEditing: () => void;
  onDiscard: () => void;
}) {
  return (
    <Modal
      open={open}
      title={i18nText(
        'settingsMcpManagement',
        'auto.discard_unsaved_changes_title'
      )}
      okText={i18nText('settingsMcpManagement', 'auto.discard_unsaved_changes')}
      cancelText={i18nText('settingsMcpManagement', 'auto.continue_editing')}
      okButtonProps={{ danger: true }}
      onCancel={onContinueEditing}
      onOk={onDiscard}
    >
      <Typography.Text>
        {i18nText(
          'settingsMcpManagement',
          'auto.discard_unsaved_changes_description'
        )}
      </Typography.Text>
    </Modal>
  );
}

export function McpCopyInstanceModal({
  source,
  form,
  saving,
  onClose,
  onSave
}: {
  source: ConsoleMcpInstance | null;
  form: FormInstance<CopySettingsMcpInstanceBody>;
  saving: boolean;
  onClose: () => void;
  onSave: (
    source: ConsoleMcpInstance,
    values: CopySettingsMcpInstanceBody
  ) => void;
}) {
  const can = useConsoleOperationAccess();
  return (
    <Modal
      open={Boolean(source)}
      title={i18nText('settingsMcpManagement', 'auto.copy_instance_title')}
      okText={i18nText('settingsMcpManagement', 'auto.copy_action')}
      okButtonProps={{ disabled: !can('mcp.instances.copy') }}
      confirmLoading={saving}
      onCancel={onClose}
      onOk={() => form.submit()}
    >
      <Form
        disabled={!can('mcp.instances.copy')}
        form={form}
        layout="vertical"
        onFinish={(values) => source && onSave(source, values)}
      >
        <Form.Item
          name="instance_id"
          label="instance_id"
          rules={[{ required: true }]}
        >
          <Input />
        </Form.Item>
        <Form.Item
          name="name"
          label={i18nText('settings', 'auto.instance_name')}
          rules={[{ required: true }]}
        >
          <Input />
        </Form.Item>
      </Form>
    </Modal>
  );
}

export function McpInstanceEditorModal({
  open,
  instance,
  form,
  saving,
  onClose,
  onSave
}: {
  open: boolean;
  instance: ConsoleMcpInstance | null;
  form: FormInstance<SaveConsoleMcpInstanceBody>;
  saving: boolean;
  onClose: () => void;
  onSave: (values: SaveConsoleMcpInstanceBody) => void;
}) {
  const { t } = useTranslation('settingsMcpManagement');
  const generateIdLabel = t('auto.generate_id', { field: 'instance_id' });
  const can = useConsoleOperationAccess();
  const canSave = can(instance ? 'mcp.instances.update' : 'mcp.instances.create');
  return (
    <Modal
      open={open}
      title={
        instance
          ? i18nText('settings', canSave ? 'auto.edit' : 'auto.view')
          : i18nText('settings', 'auto.new')
      }
      onCancel={onClose}
      onOk={() => form.submit()}
      okButtonProps={{ disabled: !canSave }}
      confirmLoading={saving}
    >
      <Form disabled={!canSave} form={form} layout="vertical" onFinish={(values) => canSave && onSave(values)}>
        <Form.Item htmlFor="instance_id" label="instance_id" required>
          {instance ? (
            <Form.Item name="instance_id" noStyle rules={[{ required: true }]}>
              <Input disabled id="instance_id" />
            </Form.Item>
          ) : (
            <Space.Compact block>
              <Form.Item
                name="instance_id"
                noStyle
                rules={[{ required: true }]}
              >
                <Input id="instance_id" />
              </Form.Item>
              <Tooltip title={generateIdLabel}>
                <Button
                  htmlType="button"
                  icon={<ReloadOutlined />}
                  aria-label={generateIdLabel}
                  onClick={() =>
                    form.setFieldValue('instance_id', buildRandomToolIdSeed())
                  }
                />
              </Tooltip>
            </Space.Compact>
          )}
        </Form.Item>
        <Form.Item name="name" label="name" rules={[{ required: true }]}>
          <Input />
        </Form.Item>
        <Form.Item name="description_short" label="description_short">
          <Input />
        </Form.Item>
        <Form.Item name="status" label={i18nText('settings', 'auto.status')} rules={[{ required: true }]}>
          <Select
            options={mcpStatusOptions(t)}
          />
        </Form.Item>
        <Form.Item
          name="default_entry_path"
          label="default_entry_path"
          rules={[{ required: true }]}
        >
          <Input />
        </Form.Item>
        <Form.Item
          name="webmcp_exposure"
          label="WebMCP"
          getValueProps={(value) => ({
            checked: value === 'authenticated_session'
          })}
          getValueFromEvent={(checked: boolean) =>
            checked ? 'authenticated_session' : 'disabled'
          }
        >
          <Switch />
        </Form.Item>
      </Form>
    </Modal>
  );
}
