import { DebugVariablesPane } from '../features/agent-flow/components/debug-console/variables/DebugVariablesPane';
import { AnswerSnapshotTrace } from '../features/agent-flow/components/debug-console/conversation/AnswerSnapshotTrace';
import { CollapseShell } from '../shared/ui/collapse-shell/CollapseShell';
import { ApplicationTemplateCatalogList } from '../features/settings/components/extension-center/ApplicationTemplateCatalogList';
import { CommunicationChatStyleBoundaryScene } from './scene-fixtures/notifications/communications';
import { seedStyleBoundaryCommunicationChatFetch } from './scene-fixtures/notifications/communications-fetch';
import {
  NotificationInboxStyleBoundaryScene,
  NotificationLogsStyleBoundaryScene,
  NotificationSettingsStyleBoundaryScene
} from './scene-fixtures/notifications';
import { CollectorStyleBoundaryScene } from './scene-fixtures/collector';
import { seedStyleBoundaryCollectorFetch } from './scene-fixtures/collector/data';
import {
  seedStyleBoundaryNotificationFetch,
  seedStyleBoundaryNotificationSettingsFetch
} from './scene-fixtures/notifications/data';
import { SettingsOrganizationStyleBoundaryScene } from './SettingsOrganizationStyleBoundaryScene';
import { seedStyleBoundaryOrganizationFetch } from './scene-fixtures/settings/organization';
import { seedStyleBoundaryEventsFetch } from './scene-fixtures/settings/events';
import type { ReactNode } from 'react';
import { AssistantPreviewScene } from './scene-fixtures/AssistantPreviewScene';
import { Menu } from 'antd';

import { AnonymousAppRuntime } from '../app/AnonymousAppRuntime';
import { AppRouterProvider } from '../app/router';
import { AppShellFrame } from '../app-shell/AppShellFrame';
import { createAccountMenuItems } from '../app-shell/account-menu-items';
import { AgentFlowEditorShell } from '../features/agent-flow/components/editor/AgentFlowEditorShell';
import { VariableGroupsField } from '../features/agent-flow/components/bindings/VariableGroupsField';
import type { FlowSelectorOption } from '../features/agent-flow/lib/selector-options';
import { EmbeddedAppsPage } from '../features/embedded-apps/pages/EmbeddedAppsPage';
import { FrontStagePage } from '../features/frontstage/pages/FrontStagePage';
import { SchemaFormDrawer } from '../shared/schema-ui/v1/form-drawer/SchemaFormDrawer';
import { McpTemplateLibrary } from '../features/settings/components/mcp-management/bundle/McpTemplateLibrary';
import { PluginUploadInstallModal } from '../features/settings/components/model-providers/installation/PluginUploadInstallModal';
import '../features/settings/components/model-providers/model-provider-panel.css';
import '../features/settings/components/model-providers/model-provider-drawer.css';
import type { UploadFile } from 'antd/es/upload/interface';
import {
  createStyleBoundaryFrontstagePageContent,
  createStyleBoundaryOrchestrationState,
  seedStyleBoundaryApplicationFetch,
  seedStyleBoundaryAuth,
  seedStyleBoundaryCommonFetch,
  seedStyleBoundaryFrontstageFetch,
  seedStyleBoundarySettingsFetch,
  seedStyleBoundaryTemplateFetch
} from './scene-fixtures';
import { SettingsMcpManagementStyleBoundaryScene } from './SettingsMcpManagementStyleBoundaryScene';
import { SettingsSystemRuntimeStyleBoundaryScene } from './SettingsSystemRuntimeStyleBoundaryScene';
import { useAuthStore } from '../state/auth-store';
import {
  createStyleBoundaryJsonResponse,
  getStyleBoundaryRequestUrl
} from './scene-fixtures/common-fetch';
import type { StyleBoundaryRuntimeScene } from './types';
import './style-boundary-fixtures.css';

function renderApplicationTemplateCatalogScene() {
  return (
    <div style={{ height: 600, display: 'flex', flexDirection: 'column' }}>
      <ApplicationTemplateCatalogList
        items={[
          {
            template_id: 'wiki',
            catalog_id: 'official/wiki',
            name: 'Wiki',
            description: 'Knowledge workspace',
            release_version: 1,
            checksum: 'fixture',
            installed_release_version: null,
            installed_checksum: null,
            source: 'official'
          }
        ]}
        total={1}
        loading={false}
        failed={false}
        hasMore={false}
        canInstall
        onLoadMore={async () => {}}
        onInstall={() => {}}
      />
    </div>
  );
}

function getAccountPopupChildren() {
  const items = createAccountMenuItems() ?? [];
  const firstItem = items[0];

  if (
    !firstItem ||
    typeof firstItem !== 'object' ||
    !('children' in firstItem) ||
    !Array.isArray(firstItem.children)
  ) {
    return [];
  }

  return firstItem.children;
}

function renderShellScene(pathname: string, page: ReactNode) {
  seedStyleBoundaryCommonFetch();
  seedStyleBoundaryAuth();

  return <AppShellFrame pathname={pathname}>{page}</AppShellFrame>;
}

function renderRouterScene(
  pathname: string,
  options: { authenticated?: boolean } = {}
) {
  seedStyleBoundaryCommonFetch();
  if (options.authenticated === false) {
    useAuthStore.getState().setAnonymous();
  } else {
    seedStyleBoundaryAuth();
  }
  window.history.replaceState({}, '', pathname);

  return <AppRouterProvider />;
}

function renderRouteManagementScene() {
  seedStyleBoundarySettingsFetch();
  const scene = renderRouterScene('/settings/ui-management/routes');
  const fallbackFetch = globalThis.fetch;
  globalThis.fetch = async (input, init) => {
    const url = new URL(
      getStyleBoundaryRequestUrl(input),
      window.location.origin
    );
    if (url.pathname === '/api/console/frontstage/pages') {
      return createStyleBoundaryJsonResponse({
        data: [
          {
            id: 'navigation-group',
            title: 'Workspace',
            kind: 'group',
            placement: 'topbar',
            children: [
              {
                id: 'navigation-page',
                title: 'Overview',
                kind: 'page',
                placement: 'sidebar',
                children: []
              }
            ]
          },
          {
            id: 'navigation-tasks',
            title: 'Tasks',
            kind: 'page',
            placement: 'topbar',
            children: []
          }
        ],
        meta: null
      });
    }
    return fallbackFetch(input, init);
  };
  return scene;
}

function renderEventsScene() {
  seedStyleBoundarySettingsFetch();
  const scene = renderRouterScene('/settings/events');
  seedStyleBoundaryEventsFetch();
  return scene;
}

function renderPublicRouterScene(pathname: string) {
  seedStyleBoundaryCommonFetch();
  useAuthStore.getState().setAnonymous();
  window.history.replaceState({}, '', pathname);

  return <AnonymousAppRuntime />;
}

const variableGroupSelectorOptions: FlowSelectorOption[] = [
  {
    nodeId: 'node-source',
    nodeLabel: 'Source',
    outputKey: 'text',
    outputLabel: 'text',
    valueType: 'string',
    value: ['node-source', 'text'],
    displayLabel: 'Source/text'
  }
];

const styleBoundaryPluginUploadFile = [
  {
    uid: 'style-boundary-plugin-package',
    name: `${'a'.repeat(256)}.1flowbasepkg`,
    status: 'done'
  }
] as UploadFile[];

function renderVariableGroupsScene(
  width: 420 | 300,
  layout: 'regular' | 'compact'
) {
  return (
    <div
      className="agent-flow-editor__detail-dock style-boundary-variable-groups-scene"
      data-layout={layout}
      style={{
        display: 'grid',
        height: 'auto',
        inset: 'auto',
        minHeight: 0,
        position: 'relative',
        width
      }}
    >
      <VariableGroupsField
        ariaLabel="Variable groups"
        options={variableGroupSelectorOptions}
        value={[
          {
            key: 'primary_group',
            valueType: 'string',
            candidates: [
              ['node-source', 'text'],
              ['node-source', 'text']
            ]
          }
        ]}
        onChange={() => undefined}
      />
    </div>
  );
}

export const renderers: Record<string, StyleBoundaryRuntimeScene['render']> = {
  'component.communication-chat.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryCommunicationChatFetch();
    return <CommunicationChatStyleBoundaryScene />;
  },
  'component.communication-chat.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryCommunicationChatFetch();
    return <CommunicationChatStyleBoundaryScene />;
  },
  'page.notification-logs.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationSettingsFetch();
    return <NotificationLogsStyleBoundaryScene />;
  },
  'page.notification-logs.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationSettingsFetch();
    return <NotificationLogsStyleBoundaryScene />;
  },
  'page.settings-notifications.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationSettingsFetch();
    return <NotificationSettingsStyleBoundaryScene />;
  },
  'page.settings-notifications.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationSettingsFetch();
    return <NotificationSettingsStyleBoundaryScene />;
  },
  'component.notification-inbox.narrow-desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationFetch();
    return <NotificationInboxStyleBoundaryScene width={480} />;
  },
  'component.notification-channels.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationFetch();
    return <NotificationInboxStyleBoundaryScene selectChannel={false} />;
  },
  'component.notification-channels.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationFetch();
    return <NotificationInboxStyleBoundaryScene selectChannel={false} />;
  },
  'component.notification-inbox.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationFetch();
    return <NotificationInboxStyleBoundaryScene />;
  },
  'component.notification-inbox.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryNotificationFetch();
    return <NotificationInboxStyleBoundaryScene />;
  },
  'component.application-collector-catalog.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryCollectorFetch();
    return <CollectorStyleBoundaryScene installation={false} />;
  },
  'component.application-collector-catalog.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryCollectorFetch();
    return <CollectorStyleBoundaryScene installation={false} />;
  },
  'component.application-collector-installation.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryCollectorFetch();
    return <CollectorStyleBoundaryScene installation={true} />;
  },
  'component.application-collector-installation.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryCollectorFetch();
    return <CollectorStyleBoundaryScene installation={true} />;
  },
  'page.settings-members.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryOrganizationFetch();
    return <SettingsOrganizationStyleBoundaryScene tab="members" />;
  },
  'page.settings-members.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryOrganizationFetch();
    return <SettingsOrganizationStyleBoundaryScene tab="members" />;
  },
  'page.settings-departments.desktop': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryOrganizationFetch();
    return <SettingsOrganizationStyleBoundaryScene tab="departments" />;
  },
  'page.settings-departments.mobile': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    seedStyleBoundaryOrganizationFetch();
    return <SettingsOrganizationStyleBoundaryScene tab="departments" />;
  },
  'component.variable-groups.regular': () =>
    renderVariableGroupsScene(420, 'regular'),
  'component.variable-groups.compact': () =>
    renderVariableGroupsScene(300, 'compact'),
  'component.agent-flow-node-detail': () => {
    seedStyleBoundaryAuth();
    seedStyleBoundaryApplicationFetch();

    return (
      <div
        className="style-boundary-agent-flow-node-detail"
        style={{ width: 'min(100%, 1280px)', height: 'min(100dvh, 800px)' }}
      >
        <AgentFlowEditorShell
          applicationId="app-1"
          applicationName="Support Agent"
          initialState={createStyleBoundaryOrchestrationState()}
          nodeCatalog={{ nodes: [] }}
        />
      </div>
    );
  },
  'component.embedded-agent-assistant-preview': () => {
    seedStyleBoundaryCommonFetch();
    seedStyleBoundaryAuth();
    return <AssistantPreviewScene />;
  },
  'component.account-popup': () => (
    <div className="app-shell-account-popup">
      <Menu
        mode="vertical"
        selectable={false}
        items={getAccountPopupChildren()}
      />
    </div>
  ),
  'component.debug-disclosure': () => (
    <div style={{ maxWidth: 640 }}>
      <div style={{ height: 240 }}>
        <DebugVariablesPane
          sidebarWidth={180}
          groups={['Input', 'Output', 'Context'].map((title) => ({
            title,
            items: [{ key: title, label: `${title}/query`, value: title }]
          }))}
        />
      </div>
      <AnswerSnapshotTrace
        snapshot={{
          kind: 'answer',
          text: 'Result',
          outputPayload: {},
          complete: true,
          materializedFrom: 'answer',
          answerNodeId: null,
          answerNodeRunId: null
        }}
      />
    </div>
  ),
  'component.collapse-shell': () => (
    <CollapseShell
      defaultActiveKey={['input']}
      items={[
        { key: 'input', header: 'Input', children: 'Query' },
        { key: 'output', header: 'Output', children: 'Result' }
      ]}
    />
  ),
  'component.account-trigger': () => (
    <Menu
      className="app-shell-account-menu"
      mode="horizontal"
      selectable={false}
      items={createAccountMenuItems()}
      openKeys={['account']}
    />
  ),
  'component.schema-form-drawer': () => (
    <SchemaFormDrawer
      open
      resizable
      title="Password 配置"
      schema={{
        schema_version: '1.0.0',
        fields: [
          {
            key: 'name',
            label: '标识',
            type: 'string',
            read_only: true
          },
          {
            key: 'title',
            label: '名称',
            type: 'string',
            required: true
          },
          {
            key: 'description',
            label: '说明',
            type: 'string',
            control: 'textarea'
          },
          {
            key: 'enabled',
            label: '启用',
            type: 'boolean'
          }
        ]
      }}
      initialValues={{
        name: 'password-local',
        title: 'Password',
        description: 'Local password authentication',
        enabled: true
      }}
      onCancel={() => undefined}
      onSubmit={() => undefined}
    />
  ),
  'component.plugin-upload-install-modal': () => (
    <PluginUploadInstallModal
      open
      submitting={false}
      resultSummary={null}
      errorMessage="Plugin upload failed. Check the package and try again."
      fileList={styleBoundaryPluginUploadFile}
      onClose={() => undefined}
      onChange={() => undefined}
      onSubmit={() => undefined}
    />
  ),
  'page.home': () => renderRouterScene('/'),
  'page.frontstage': () => {
    seedStyleBoundaryFrontstageFetch();

    return renderShellScene(
      '/frontstage',
      <FrontStagePage
        workspaceId="workspace-1"
        pageId="page-1"
        initialPageTree={[
          { id: 'page-1', title: 'Landing', kind: 'page', show_title: true }
        ]}
        pageContent={createStyleBoundaryFrontstagePageContent()}
      />
    );
  },
  'page.application-detail': () => {
    seedStyleBoundaryApplicationFetch();
    return renderRouterScene('/applications/app-1/orchestration');
  },
  'page.application-monitoring': () => {
    seedStyleBoundaryApplicationFetch();
    return renderRouterScene('/applications/app-1/monitoring');
  },
  'page.application-api': () => {
    seedStyleBoundaryApplicationFetch();
    return renderRouterScene('/applications/app-1/api');
  },
  'page.application-logs-mobile': () => {
    seedStyleBoundaryApplicationFetch();
    return renderRouterScene('/applications/app-1/logs');
  },
  'page.application-logs': () => {
    seedStyleBoundaryApplicationFetch();
    return renderRouterScene('/applications/app-1/logs');
  },
  'page.embedded-apps': () =>
    renderShellScene('/embedded-apps', <EmbeddedAppsPage />),
  'component.application-template-catalog.desktop':
    renderApplicationTemplateCatalogScene,
  'component.application-template-catalog.mobile':
    renderApplicationTemplateCatalogScene,
  'page.settings-extension-center-agent-flow': () => {
    seedStyleBoundaryTemplateFetch();
    return renderRouterScene('/settings/extension-center/agent-flow');
  },
  'page.settings-extension-center-mcp': () => {
    seedStyleBoundarySettingsFetch();
    return renderShellScene(
      '/settings/extension-center/mcp',
      <McpTemplateLibrary variant="compact" />
    );
  },
  'page.settings': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/model-providers');
  },
  'page.settings-events.desktop': renderEventsScene,
  'page.settings-events.mobile': renderEventsScene,
  'page.settings-i18n.desktop': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/i18n');
  },
  'page.settings-i18n.mobile': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/i18n');
  },
  'page.settings-applications': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/applications');
  },
  'page.settings-backups.desktop': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/backups');
  },
  'page.settings-backups.mobile': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/backups');
  },
  'page.settings-ui-routes.desktop': renderRouteManagementScene,
  'page.settings-ui-routes.mobile': renderRouteManagementScene,
  'page.settings-ui-components': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/ui-management/components');
  },
  'page.settings-system.desktop': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/system');
  },
  'page.settings-system.mobile': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/system');
  },
  'page.settings-system-runtime': () => {
    seedStyleBoundarySettingsFetch();
    return <SettingsSystemRuntimeStyleBoundaryScene />;
  },
  'page.settings-mcp-management': () => {
    seedStyleBoundarySettingsFetch();
    return <SettingsMcpManagementStyleBoundaryScene />;
  },
  'page.settings-docs': () => {
    seedStyleBoundarySettingsFetch();
    return renderRouterScene('/settings/docs?category=console');
  },
  'page.me': () => renderRouterScene('/me/profile'),
  'page.sign-in': () => renderPublicRouterScene('/sign-in')
};
