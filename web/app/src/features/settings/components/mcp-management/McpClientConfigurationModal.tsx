import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { buildCodexCommands } from './client-configuration/codex-commands';
import {
  quotePosix,
  quotePowerShell,
  quoteWindowsCommand
} from './client-configuration/command-quoting';
import { OAuthConfiguration } from './client-configuration/OAuthConfiguration';
import { ChatGptConfiguration } from './client-configuration/ChatGptConfiguration';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import KeyOutlined from '@ant-design/icons/es/icons/KeyOutlined';
import SaveOutlined from '@ant-design/icons/es/icons/SaveOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, App, Button, Form, Input, Space, Tabs, Typography } from 'antd';
import { lazy, Suspense, useMemo, useState } from 'react';

import type { ConsoleMcpInstance } from '@1flowbase/api-client';
import { i18nText } from '../../../../shared/i18n/text';
import { FixedHeightModal } from '../../../../shared/ui/fixed-height-modal/FixedHeightModal';
import { JsonPreviewBlock } from '../../../../shared/ui/json-preview/JsonPreviewBlock';
import type { ClientCommand } from './McpCommandPreview';
import { useAuthStore } from '../../../../state/auth-store';
import {
  deleteSettingsMcpClientCredential,
  fetchSettingsMcpClientCredential,
  saveSettingsMcpClientCredential
} from '../../api/mcp-management';

function buildCodexRemoveCommands(instanceName: string) {
  return [
    {
      title: 'macOS / Linux Shell',
      language: 'bash',
      command: `codex mcp remove ${quotePosix(instanceName)}`
    },
    {
      title: 'Windows PowerShell',
      language: 'powershell',
      command: `codex mcp remove ${quotePowerShell(instanceName)}`
    },
    {
      title: 'Windows CMD',
      language: 'bat',
      command: `codex mcp remove ${quoteWindowsCommand(instanceName)}`
    }
  ];
}

function buildClaudeCodeCommands(
  instanceName: string,
  endpoint: string,
  apiKey: string
) {
  const addCommand = `claude mcp add --scope user --transport http ${quoteWindowsCommand(instanceName)} ${quoteWindowsCommand(endpoint)} --header ${quoteWindowsCommand(`Authorization: Bearer ${apiKey}`)}`;
  return [
    {
      title: 'macOS / Linux Shell',
      language: 'bash',
      command: `claude mcp remove --scope user ${quotePosix(instanceName)} >/dev/null 2>&1 || true; ${addCommand}`
    },
    {
      title: 'Windows PowerShell',
      language: 'powershell',
      command: `claude mcp remove --scope user ${quotePowerShell(instanceName)} 2>$null; ${addCommand}`
    }
  ];
}

function buildClaudeCodeRemoveCommands(instanceName: string) {
  return [
    {
      title: 'macOS / Linux Shell',
      language: 'bash',
      command: `claude mcp remove --scope user ${quotePosix(instanceName)}`
    },
    {
      title: 'Windows PowerShell',
      language: 'powershell',
      command: `claude mcp remove --scope user ${quotePowerShell(instanceName)}`
    }
  ];
}

function buildOpenCodeCommands(
  instanceName: string,
  endpoint: string,
  apiKey: string
) {
  const addCommand = `opencode mcp add ${quoteWindowsCommand(instanceName)} --url ${quoteWindowsCommand(endpoint)} --header ${quoteWindowsCommand(`Authorization=Bearer ${apiKey}`)}`;
  return [
    {
      title: 'macOS / Linux Shell',
      language: 'bash',
      command: addCommand
    },
    {
      title: 'Windows PowerShell',
      language: 'powershell',
      command: addCommand
    }
  ];
}

const CommandPreview = lazy(() =>
  import('./McpCommandPreview').then(({ McpCommandPreview }) => ({
    default: McpCommandPreview
  }))
);

const renderAgentCommands = (
  commands:
    | {
        install: ClientCommand[] | null;
        remove: ClientCommand[] | null;
      }
    | undefined
) => (
  <Space orientation="vertical" size="middle" style={{ width: '100%' }}>
    <Space orientation="vertical" size="small" style={{ width: '100%' }}>
      <Typography.Title level={5} style={{ margin: 0 }}>
        {i18nText('settingsMcpManagement', 'auto.install_update_commands')}
      </Typography.Title>
      {commands?.install ? (
        <Suspense fallback={null}>
          <CommandPreview
            commands={commands.install}
            ariaLabel={i18nText(
              'settingsMcpManagement',
              'auto.install_update_command_preview'
            )}
          />
        </Suspense>
      ) : (
        <Typography.Text type="secondary">
          {i18nText(
            'settingsMcpManagement',
            'auto.enter_api_key_to_generate_commands'
          )}
        </Typography.Text>
      )}
    </Space>
    <Space orientation="vertical" size="small" style={{ width: '100%' }}>
      <Typography.Title level={5} style={{ margin: 0 }}>
        {i18nText('settingsMcpManagement', 'auto.remove_commands')}
      </Typography.Title>
      {commands?.remove ? (
        <Suspense fallback={null}>
          <CommandPreview
            commands={commands.remove}
            ariaLabel={i18nText(
              'settingsMcpManagement',
              'auto.remove_command_preview'
            )}
          />
        </Suspense>
      ) : (
        <Alert
          type="warning"
          showIcon
          title={i18nText(
            'settingsMcpManagement',
            'auto.open_code_remove_unsupported'
          )}
          description={i18nText(
            'settingsMcpManagement',
            'auto.open_code_remove_configuration_path'
          )}
        />
      )}
    </Space>
  </Space>
);

export function McpClientConfigurationModal({
  instance,
  onClose
}: {
  instance: ConsoleMcpInstance | null;
  onClose: () => void;
}) {
  return instance ? (
    <ClientConfigurationSession
      key={instance.instance_id}
      instance={instance}
      onClose={onClose}
    />
  ) : null;
}

function ClientConfigurationSession({
  instance,
  onClose
}: {
  instance: ConsoleMcpInstance;
  onClose: () => void;
}) {
  const can = useConsoleOperationAccess();
  const csrfToken = useAuthStore((state) => state.csrfToken ?? '');
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState<string>();
  const [clientTab, setClientTab] = useState('common');
  const credentialQueryKey = [
    'settings',
    'mcp-management',
    'client-credential',
    instance.instance_id
  ] as const;
  const credentialQuery = useQuery({
    queryKey: credentialQueryKey,
    queryFn: () => fetchSettingsMcpClientCredential(instance.instance_id)
  });

  const saved = credentialQuery.data?.saved ?? false;
  const apiKey = draft ?? (saved ? (credentialQuery.data?.api_key ?? '') : '');

  const saveMutation = useMutation({
    mutationFn: (submitted: string) =>
      saveSettingsMcpClientCredential(
        instance.instance_id,
        submitted,
        csrfToken
      ),
    onSuccess: (_, submitted) => {
      queryClient.setQueryData(credentialQueryKey, {
        saved: true,
        api_key: submitted
      });
      message.success(i18nText('settingsMcpManagement', 'auto.api_key_saved'));
    }
  });
  const deleteMutation = useMutation({
    mutationFn: () =>
      deleteSettingsMcpClientCredential(instance.instance_id, csrfToken),
    onSuccess: () => {
      queryClient.setQueryData(credentialQueryKey, { saved: false });
      setDraft(undefined);
      message.success(
        i18nText('settingsMcpManagement', 'auto.saved_api_key_deleted')
      );
    }
  });

  const instanceId = instance.instance_id;
  const endpoint = `${window.location.origin}/api/mcp/${encodeURIComponent(instanceId)}`;
  const configuration = useMemo(
    () => ({
      mcpServers: {
        [instanceId]: {
          serverUrl: endpoint,
          headers: {
            Authorization: `Bearer ${apiKey.trim() ? apiKey : 'YOUR_API_TOKEN'}`
          }
        }
      }
    }),
    [apiKey, endpoint, instanceId]
  );
  const commandTabs = useMemo(() => {
    const installEnabled = Boolean(apiKey.trim());
    return {
      codex: {
        install: installEnabled
          ? buildCodexCommands(instance.instance_id, endpoint, apiKey)
          : null,
        remove: buildCodexRemoveCommands(instance.instance_id)
      },
      claudeCode: {
        install: installEnabled
          ? buildClaudeCodeCommands(instance.instance_id, endpoint, apiKey)
          : null,
        remove: buildClaudeCodeRemoveCommands(instance.instance_id)
      },
      openCode: {
        install: installEnabled
          ? buildOpenCodeCommands(instance.instance_id, endpoint, apiKey)
          : null,
        remove: null
      }
    };
  }, [apiKey, endpoint, instance]);
  return (
    <FixedHeightModal
      title={i18nText(
        'settingsMcpManagement',
        'auto.client_configuration_title'
      )}
      open
      onCancel={onClose}
      footer={[
        <Button key="close" onClick={onClose}>
          {i18nText('settings', 'auto.off')}
        </Button>,
        ...(clientTab === 'oauth'
          ? []
          : [
              <Button
                key="delete"
                danger
                icon={<DeleteOutlined />}
                disabled={!saved || !can('mcp.client_credential.delete')}
                hidden={clientTab === 'chatgpt'}
                loading={deleteMutation.isPending}
                onClick={() => deleteMutation.mutate()}
              >
                {i18nText('settingsMcpManagement', 'auto.clear_credential')}
              </Button>,
              <Button
                key="save"
                type="primary"
                icon={<SaveOutlined />}
                disabled={!apiKey.trim() || !can('mcp.client_credential.save')}
                hidden={clientTab === 'chatgpt'}
                loading={saveMutation.isPending}
                onClick={() => saveMutation.mutate(apiKey)}
              >
                {i18nText('settingsMcpManagement', 'auto.save_api_key')}
              </Button>
            ])
      ]}
      className="mcp-management__client-configuration-modal"
      scrollBodyClassName="mcp-management__client-configuration-scroll-body"
      width={720}
      destroyOnHidden
    >
      <Space orientation="vertical" size="middle" style={{ width: '100%' }}>
        <Alert
          type="info"
          showIcon
          title={i18nText(
            'settingsMcpManagement',
            'auto.api_key_encrypted_storage_notice'
          )}
          action={
            <Button
              href="/settings/api-key-authentication"
              icon={<KeyOutlined />}
            >
              {i18nText('settingsMcpManagement', 'auto.generate_api_key')}
            </Button>
          }
        />
        <Form layout="vertical">
          <Form.Item label={i18nText('settingsMcpManagement', 'auto.api_key')}>
            <Input.Password
              aria-label={i18nText('settingsMcpManagement', 'auto.api_key')}
              value={apiKey}
              onChange={(event) => setDraft(event.target.value)}
              autoComplete="off"
            />
          </Form.Item>
        </Form>
        <Alert
          type="warning"
          showIcon
          title={i18nText(
            'settingsMcpManagement',
            'auto.client_config_plaintext_notice'
          )}
        />
        <Tabs
          activeKey={clientTab}
          onChange={setClientTab}
          items={[
            {
              key: 'common',
              label: i18nText('settingsMcpManagement', 'auto.common'),
              children: (
                <JsonPreviewBlock
                  collapsible={false}
                  copyAriaLabel={i18nText(
                    'settingsMcpManagement',
                    'auto.copy_complete_json_configuration'
                  )}
                  fullscreenAriaLabel={i18nText(
                    'settingsMcpManagement',
                    'auto.enlarge_complete_json_configuration'
                  )}
                  title={i18nText(
                    'settingsMcpManagement',
                    'auto.complete_json_configuration'
                  )}
                  value={configuration}
                />
              )
            },
            {
              key: 'chatgpt',
              label: 'ChatGPT',
              children: (
                <ChatGptConfiguration instanceId={instance.instance_id} />
              )
            },
            {
              key: 'oauth',
              label: 'OAuth',
              children: <OAuthConfiguration instanceId={instance.instance_id} />
            },
            {
              key: 'codex',
              label: 'Codex',
              children: renderAgentCommands(commandTabs?.codex)
            },
            {
              key: 'claude-code',
              label: 'Claude Code',
              children: renderAgentCommands(commandTabs?.claudeCode)
            },
            {
              key: 'opencode',
              label: 'OpenCode',
              children: renderAgentCommands(commandTabs?.openCode)
            }
          ]}
        />
      </Space>
    </FixedHeightModal>
  );
}
