import { useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  App,
  Button,
  Form,
  Input,
  Modal,
  Select,
  Space,
  Typography
} from 'antd';

import { useAuthStore } from '../../../state/auth-store';
import { useConsoleOperationAccess } from '../../../state/console-operation-access';
import { i18nText } from '../../../shared/i18n/text';
import { copyTextToClipboard } from '../../../shared/ui/clipboard/copy-text';
import {
  createSettingsPersonalAccessToken,
  fetchSettingsPersonalAccessTokenRoleOptions,
  settingsPersonalAccessTokenRoleOptionsQueryKey,
  settingsPersonalAccessTokensQueryKey,
  type CreateSettingsPersonalAccessTokenInput
} from '../api/identity-access/personal-access-tokens';
import './personal-access-tokens-panel.css';

export function PersonalAccessTokenCreateModal({
  open,
  onClose,
  onFill
}: {
  open: boolean;
  onClose: () => void;
  onFill?: (key: string) => void;
}) {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const actor = useAuthStore((state) => state.actor);
  const can = useConsoleOperationAccess();
  const canCreate = can('create_user_api_key');
  const [createForm] = Form.useForm<CreateSettingsPersonalAccessTokenInput>();
  const [createdKey, setCreatedKey] = useState<string | null>(null);
  const roleOptionsQuery = useQuery({
    queryKey: settingsPersonalAccessTokenRoleOptionsQueryKey,
    queryFn: fetchSettingsPersonalAccessTokenRoleOptions,
    enabled: open && canCreate
  });
  const createMutation = useMutation({
    mutationFn: async (values: CreateSettingsPersonalAccessTokenInput) => {
      if (!csrfToken) throw new Error('missing csrf token');
      const { token } = await createSettingsPersonalAccessToken(
        values,
        csrfToken
      );
      if (!token) throw new Error('missing created API key');
      setCreatedKey(token);
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: settingsPersonalAccessTokensQueryKey
      });
    }
  });

  const expirationOptions = useMemo(
    () => [
      {
        value: '30d',
        label: i18nText('settings', 'auto.expiration_thirty_days')
      },
      {
        value: '1y',
        label: i18nText('settings', 'auto.expiration_one_year')
      },
      {
        value: '3y',
        label: i18nText('settings', 'auto.expiration_three_years')
      },
      {
        value: 'never',
        label: i18nText('settings', 'auto.never_expires')
      }
    ],
    []
  );
  const roleOptions = useMemo(() => {
    const roles = roleOptionsQuery.data ?? [];
    if (roles.length) {
      return roles.map((role) => ({
        value: role.code,
        label:
          role.name === role.code ? role.name : `${role.name} (${role.code})`
      }));
    }

    return actor?.effective_display_role
      ? [
          {
            value: actor.effective_display_role,
            label: actor.effective_display_role
          }
        ]
      : [];
  }, [actor?.effective_display_role, roleOptionsQuery.data]);

  useEffect(() => {
    if (!open || createdKey || !roleOptions.length) {
      return;
    }

    const currentRoleCode = createForm.getFieldValue('role_code') as
      | string
      | undefined;
    if (roleOptions.some((option) => option.value === currentRoleCode)) {
      return;
    }

    const preferredRole =
      roleOptions.find(
        (option) => option.value === actor?.effective_display_role
      ) ?? roleOptions[0];
    createForm.setFieldValue('role_code', preferredRole.value);
  }, [
    actor?.effective_display_role,
    createForm,
    createdKey,
    open,
    roleOptions
  ]);

  const close = () => {
    if (createMutation.isPending) return;
    if (!createdKey) createForm.resetFields();
    createMutation.reset();
    setCreatedKey(null);
    onClose();
  };

  const copy = async () => {
    if (!createdKey) return;
    try {
      await copyTextToClipboard(createdKey);
      message.success(i18nText('settings', 'auto.copied'));
    } catch {
      message.error(i18nText('settings', 'auto.copy_failed_manual'));
    }
  };

  const title = i18nText(
    'settings',
    createdKey
      ? 'auto.api_key_created'
      : onFill
        ? 'auto.create_api_key_dialog_title'
        : 'auto.create_api_key'
  );
  const submit = () => {
    if (canCreate && !createMutation.isPending) createForm.submit();
  };
  const resultActions = createdKey && [
    <Button key="close" type={onFill ? 'default' : 'text'} onClick={close}>
      {i18nText('settings', onFill ? 'auto.back' : 'auto.close')}
    </Button>,
    onFill ? (
      <Button
        key="fill"
        type="primary"
        onClick={() => {
          onFill(createdKey);
          close();
        }}
      >
        {i18nText('settings', 'auto.fill_api_key')}
      </Button>
    ) : (
      <Button
        key="copy"
        aria-label={i18nText('settings', 'auto.copy')}
        className="personal-access-tokens-panel__created-token-copy"
        onClick={copy}
      >
        {i18nText('settings', 'auto.copy')}
      </Button>
    )
  ];

  const content = createdKey ? (
    <Space
      orientation="vertical"
      className="personal-access-tokens-panel__created-token-modal"
    >
      <Typography.Text>
        {i18nText('settings', 'auto.api_key_created_once_notice')}
      </Typography.Text>
      <Typography.Text type="secondary">
        {i18nText('settings', 'auto.api_key_created_hidden_after_close')}
      </Typography.Text>
      <Typography.Text className="personal-access-tokens-panel__created-token">
        {createdKey}
      </Typography.Text>
    </Space>
  ) : (
    <>
      <Form
        form={createForm}
        clearOnDestroy
        disabled={!canCreate || createMutation.isPending}
        layout="vertical"
        onFinish={(values) => {
          if (canCreate && !createMutation.isPending)
            createMutation.mutate(values);
        }}
        style={{ marginTop: 16 }}
      >
        <Form.Item
          label={i18nText('settings', 'auto.name')}
          name="name"
          rules={[
            {
              required: true,
              message: i18nText('settings', 'auto.fill_name')
            }
          ]}
        >
          <Input autoFocus />
        </Form.Item>
        <Form.Item
          label={i18nText('settings', 'auto.role')}
          name="role_code"
          rules={[
            {
              required: true,
              message: i18nText('settings', 'auto.please_select_role')
            }
          ]}
        >
          <Select
            options={roleOptions}
            loading={roleOptionsQuery.isLoading}
            showSearch
            optionFilterProp="label"
          />
        </Form.Item>
        <Form.Item
          label={i18nText('settings', 'auto.expiration_policy')}
          name="expiration_policy"
          initialValue="1y"
          rules={[
            {
              required: true,
              message: i18nText('settings', 'auto.please_select_expiration')
            }
          ]}
        >
          <Select options={expirationOptions} />
        </Form.Item>
      </Form>
      {createMutation.isError && (
        <Alert
          type="error"
          showIcon
          title={i18nText('settings', 'auto.create_api_key_failed')}
        />
      )}
    </>
  );

  return (
    <Modal
      title={title}
      open={open}
      centered={Boolean(onFill)}
      onCancel={close}
      onOk={submit}
      confirmLoading={createMutation.isPending}
      okButtonProps={{ disabled: !canCreate }}
      cancelButtonProps={{ disabled: createMutation.isPending }}
      closable={!createMutation.isPending}
      keyboard={!createMutation.isPending}
      mask={{ closable: !createMutation.isPending }}
      okText={i18nText('settings', 'auto.create')}
      cancelText={i18nText('settings', onFill ? 'auto.back' : 'auto.cancel')}
      destroyOnHidden
      footer={resultActions || undefined}
    >
      {content}
    </Modal>
  );
}
