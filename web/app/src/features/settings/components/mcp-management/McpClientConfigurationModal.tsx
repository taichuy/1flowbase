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
import SaveOutlined from '@ant-design/icons/es/icons/SaveOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  App,
  Button,
  Flex,
  Form,
  Input,
  Space,
  Tabs,
  Typography
} from 'antd';
import { lazy, Suspense, useLayoutEffect, useMemo, useRef, useState } from 'react';

import type { ConsoleMcpInstance } from '@1flowbase/api-client';
import { i18nText } from '../../../../shared/i18n/text';
import { FixedHeightModal } from '../../../../shared/ui/fixed-height-modal/FixedHeightModal';
import { JsonPreviewBlock } from '../../../../shared/ui/json-preview/JsonPreviewBlock';
import { PersonalAccessTokenCreateModal } from '../PersonalAccessTokenCreateModal';
import type { ClientCommand } from './McpCommandPreview';
import { useAuthStore } from '../../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../../state/navigation-query-scope';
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
  const owner = useAuthStore(selectNavigationQueryScope);
  return instance ? (
    <McpClientConfigurationVisit
      key={JSON.stringify([owner, instance.instance_id])}
      owner={owner}
      instance={instance}
      onClose={onClose}
    />
  ) : null;
}

type CredentialDraft = { value: string };
type CredentialChange =
  | { kind: 'save'; apiKey: string; csrfToken: string }
  | { kind: 'delete'; draft: CredentialDraft | undefined; csrfToken: string };

function McpClientConfigurationVisit({
  instance,
  owner,
  onClose
}: {
  instance: ConsoleMcpInstance;
  owner: string;
  onClose: () => void;
}) {
  const can = useConsoleOperationAccess();
  const csrfToken = useAuthStore((state) => state.csrfToken ?? '');
  const authenticated = useAuthStore((state) => state.sessionStatus === 'authenticated');
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState<CredentialDraft>();
  const [clientTab, setClientTab] = useState('common');
  const [creatingKey, setCreatingKey] = useState(false);
  const liveVisit = useRef(false);
  useLayoutEffect(() => {
    liveVisit.current = true;
    return () => {
      liveVisit.current = false;
    };
  }, []);
  const editKey = (value: string) => setDraft({ value });
  const instanceId = instance.instance_id;
  const credentialQueryKey = [
    'settings', 'mcp-management', 'client-credential', instanceId, owner
  ] as const;
  const { data: credential } = useQuery({
    queryKey: credentialQueryKey,
    queryFn: () => fetchSettingsMcpClientCredential(instanceId),
    enabled: authenticated
  });
  const saved = credential?.saved === true;
  const apiKey = draft?.value ?? (saved ? credential.api_key ?? '' : '');

  const isCurrentSession = (token: string) => {
    const auth = useAuthStore.getState();
    return auth.sessionStatus === 'authenticated' &&
      auth.csrfToken === token && selectNavigationQueryScope(auth) === owner;
  };
  const credentialMutation = useMutation({
    scope: { id: JSON.stringify(credentialQueryKey) },
    mutationFn: async (change: CredentialChange) => {
      if (!isCurrentSession(change.csrfToken)) throw new Error('MCP credential session changed');
      if (change.kind === 'save') {
        await saveSettingsMcpClientCredential(instanceId, change.apiKey, change.csrfToken);
      } else {
        await deleteSettingsMcpClientCredential(instanceId, change.csrfToken);
      }
    },
    onSuccess: async (_receipt, change) => {
      if (!isCurrentSession(change.csrfToken)) return;
      // A pre-write read must not replace the successful write receipt.
      await queryClient.cancelQueries({ queryKey: credentialQueryKey, exact: true });
      if (!isCurrentSession(change.csrfToken)) return;
      queryClient.setQueryData(credentialQueryKey, change.kind === 'save'
        ? { saved: true, api_key: change.apiKey }
        : { saved: false });
      if (!liveVisit.current) return;
      if (change.kind === 'delete') {
        setDraft((current) => current === change.draft ? undefined : current);
      }
      message.success(i18nText('settingsMcpManagement', change.kind === 'save'
        ? 'auto.api_key_saved'
        : 'auto.saved_api_key_deleted'));
    }
  });

  const origin = window.location.origin;
  const endpoint = `${origin}/api/mcp/${encodeURIComponent(instanceId)}?origin=${encodeURIComponent(origin)}`;
  const configuration = useMemo(
    () =>
      instanceId
        ? {
            mcpServers: {
              [instanceId]: {
                url: endpoint,
                headers: {
                  Authorization: `Bearer ${apiKey.trim() ? apiKey : 'YOUR_API_TOKEN'}`
                }
              }
            }
          }
        : null,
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
    <>
      <FixedHeightModal
        title={i18nText(
          'settingsMcpManagement',
          'auto.client_configuration_title'
        )}
        open
        onCancel={onClose}
        footer={[
          <Button key="close" onClick={onClose}>
            {i18nText('settingsMcpManagement', 'auto.close')}
          </Button>,
          ...(clientTab === 'oauth'
            ? []
            : [
                <Button
                  key="delete"
                  danger
                  icon={<DeleteOutlined />}
                  disabled={credentialMutation.isPending || !saved || !can('mcp.client_credential.delete')}
                  hidden={clientTab === 'chatgpt'}
                  loading={credentialMutation.isPending && credentialMutation.variables.kind === 'delete'}
                  onClick={() => credentialMutation.mutate({ kind: 'delete', draft, csrfToken })}
                >
                  {i18nText('settingsMcpManagement', 'auto.clear_credential')}
                </Button>,
                <Button
                  key="save"
                  type="primary"
                  icon={<SaveOutlined />}
                  disabled={
                    credentialMutation.isPending || !apiKey.trim() || !can('mcp.client_credential.save')
                  }
                  hidden={clientTab === 'chatgpt'}
                  loading={credentialMutation.isPending && credentialMutation.variables.kind === 'save'}
                  onClick={() => credentialMutation.mutate({ kind: 'save', apiKey, csrfToken })}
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
          <Form layout="vertical">
            <Form.Item
              label={i18nText('settingsMcpManagement', 'auto.api_key')}
              style={{ marginBottom: 0 }}
            >
              <Flex gap="small">
                <Input.Password
                  aria-label={i18nText('settingsMcpManagement', 'auto.api_key')}
                  value={apiKey}
                  onChange={(event) => editKey(event.target.value)}
                  autoComplete="off"
                />
                <Button
                  aria-haspopup="dialog"
                  disabled={!can('create_user_api_key')}
                  onClick={() => setCreatingKey(true)}
                  autoInsertSpace={false}
                >
                  {i18nText('settingsMcpManagement', 'auto.create_api_key')}
                </Button>
              </Flex>
            </Form.Item>
          </Form>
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
                children: instance ? (
                  <ChatGptConfiguration instanceId={instance.instance_id} />
                ) : null
              },
              {
                key: 'oauth',
                label: 'OAuth',
                children: instance ? (
                  <OAuthConfiguration instanceId={instance.instance_id} />
                ) : null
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
      {instance && creatingKey && (
        <PersonalAccessTokenCreateModal
          open
          onClose={() => setCreatingKey(false)}
          onFill={editKey}
        />
      )}
    </>
  );
}
