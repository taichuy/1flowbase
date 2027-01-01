import { QueryClient } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider
} from '@tanstack/react-router';
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { App, Grid } from 'antd';
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest';
import {
  ApiClientError,
  type ConsoleApplicationDetail,
  type ConsoleApplicationApiMapping,
  type ConsoleApplicationApiPublication,
  type ConsoleApplicationManagementItem
} from '@1flowbase/api-client';
import { createDefaultWorkflowDocument } from '@1flowbase/flow-schema';

import { AppProviders } from '../../../app/AppProviders';
import {
  appI18n,
  loadApplicationI18nResources
} from '../../../shared/i18n/app-i18n';
import { seedConsoleOperationAccessForTests } from '../../../state/console-operation-access';
import { resetAuthStore } from '../../../state/auth-store';
import { applicationKinds } from '../../../test/fixtures/application-kinds';
import { renderReactFlowSceneSettled } from '../../../test/renderers/render-react-flow-scene';
import { authenticateEditor } from '../../agent-flow/_tests/fixtures/editor-auth';
import * as catalog from '../../agent-flow/api/application-node-catalog';
import * as orchestration from '../../agent-flow/api/orchestration';
import * as applications from '../../applications/api/applications';
import * as publicApi from '../../applications/api/public-api';
import * as runtime from '../../applications/api/runtime';
import { ApplicationDetailPage } from '../../applications/pages/ApplicationDetailPage';
import * as management from '../../settings/api/application-management';
import * as members from '../../settings/api/identity-access/members';
import { ApplicationManagementPanel } from '../../settings/components/application-management/ApplicationManagementPanel';

// Load the three real route modules during collection, not on the first timed
// navigation. ApplicationDetailPage still owns the lazy boundaries and routing.
import '../pages/WorkflowEditorPage';
import '../../applications/pages/WorkflowExtensionApiPage';
import '../../applications/pages/ApplicationLogsPage';

const timestamp = '2026-11-17T00:00:00Z';
function workflow(id: string): ConsoleApplicationManagementItem {
  return {
    id,
    name: `Workflow ${id}`,
    application_type: 'workflow',
    workflow_trigger_type: id === 'A' ? 'extension' : 'schedule',
    description: '',
    icon: null,
    icon_type: null,
    icon_background: null,
    created_by: 'user-1',
    created_by_display_name: 'Member',
    created_at: timestamp,
    updated_at: timestamp,
    tags: [],
    publication_status: 'unpublished',
    api_enabled: false,
    lifecycle_state: 'active',
    deletion_total_units: 0,
    deletion_completed_units: 0
  };
}
function detail(id: string): ConsoleApplicationDetail {
  return {
    ...workflow(id),
    sections: {
      orchestration: {
        status: 'ready',
        subject_kind: 'flow',
        subject_status: 'draft',
        current_subject_id: `flow-${id}`,
        current_draft_id: `draft-${id}`
      },
      api:
        id === 'A'
          ? {
              status: 'available',
              credential_kind: 'user_or_public',
              invoke_routing_mode: 'published_workflow_operation',
              invoke_path_template: '/api/ex/{operation}',
              api_capability_status: 'available',
              credentials_status: 'not_required'
            }
          : {
              status: 'unavailable',
              credential_kind: 'not_applicable',
              invoke_routing_mode: 'not_available',
              invoke_path_template: null,
              api_capability_status: 'unavailable',
              credentials_status: 'not_applicable'
            },
      logs: {
        status: 'ready',
        runs_capability_status: 'ready',
        run_object_kind: 'application_run',
        log_retention_status: 'default'
      },
      monitoring: {
        status: 'ready',
        metrics_capability_status: 'ready',
        metrics_object_kind: 'application_metrics',
        tracing_config_status: 'default'
      }
    }
  };
}
function mapping(id: string): ConsoleApplicationApiMapping {
  return {
    input: {
      query_target: 'node-workflow-start.query',
      model_target: null,
      inputs_target: null,
      history_target: null,
      attachments_target: null
    },
    output: {
      answer_selector: null,
      usage_selector: null,
      files_selector: null,
      error_selector: null
    },
    extension:
      id === 'A'
        ? { slug: 'orders/{id}', method: 'POST', response_mode: 'sync' }
        : null
  };
}
function publication(id: string): ConsoleApplicationApiPublication {
  const snapshot = mapping(id);
  return {
    id: `publication-${id}`,
    application_id: id,
    flow_id: `flow-${id}`,
    flow_version_id: `version-${id}`,
    compiled_plan_id: `plan-${id}`,
    version_sequence: 1,
    active: true,
    api_enabled: true,
    mapping_snapshot: snapshot,
    public_url: '',
    created_at: timestamp,
    created_by: 'user-1',
    operation: snapshot.extension
      ? {
          interface_id: `published_workflow_operation:${id}`,
          method: snapshot.extension.method,
          route_template: snapshot.extension.slug,
          response_mode: 'sync',
          parameter_schema: {},
          result_schema: {}
        }
      : null
  };
}

const client = new QueryClient({
  defaultOptions: { queries: { retry: false, staleTime: Infinity } }
});
beforeAll(async () => {
  await loadApplicationI18nResources();
});
beforeEach(async () => {
  window.localStorage.setItem('1flowbase.ui.locale_preference', 'zh_Hans');
  await appI18n.changeLanguage('zh_Hans');
  // The logs workspace waits for a resolved desktop or mobile breakpoint.
  vi.spyOn(Grid, 'useBreakpoint').mockReturnValue({ md: true, lg: true });
  authenticateEditor(
    [
      'list_applications',
      'get_application',
      'get_orchestration',
      'list_application_environment_variables',
      'get_workflow_schedule_trigger',
      'get_application_api_mapping',
      'get_application_api_publication',
      'publish_application_api'
    ],
    'member'
  );
  vi.spyOn(management, 'fetchSettingsApplicationManagement').mockResolvedValue({
    items: [workflow('A'), workflow('B')],
    total: 2,
    page: 1,
    page_size: 20
  });
  vi.spyOn(members, 'fetchSettingsMembers').mockResolvedValue([]);
  vi.spyOn(applications, 'fetchApplicationCatalog').mockResolvedValue({
    kinds: applicationKinds,
    collectors: [],
    types: [],
    workflow_triggers: [],
    tags: []
  });
  vi.spyOn(applications, 'fetchApplicationDetail').mockImplementation(
    async (id) => detail(id)
  );
  vi.spyOn(
    applications,
    'fetchApplicationEnvironmentVariables'
  ).mockResolvedValue([]);
  vi.spyOn(catalog, 'fetchApplicationNodeCatalog').mockResolvedValue({
    nodes: []
  });
  vi.spyOn(orchestration, 'fetchOrchestrationState').mockImplementation(
    async (id) => {
      const flowId = `flow-${id}`;
      const document = createDefaultWorkflowDocument({ flowId });
      document.graph.nodes[0]!.alias = `Start ${id}`;
      return {
        flow_id: flowId,
        messages: [],
        draft: {
          id: `draft-${id}`,
          flow_id: flowId,
          updated_at: timestamp,
          document
        },
        analysis: { diagnostics: [], node_outputs: [], variable_catalogs: [] },
        autosave_interval_seconds: 30,
        user_protection_limit: 10,
        versions: []
      };
    }
  );
  vi.spyOn(publicApi, 'fetchApplicationApiMapping').mockImplementation(
    async (id) => mapping(id)
  );
  vi.spyOn(publicApi, 'fetchWorkflowScheduleTrigger').mockResolvedValue(null);
  vi.spyOn(runtime, 'fetchApplicationRuns').mockResolvedValue({
    items: [],
    total: 0,
    page: 1,
    page_size: 20
  });
  const published = new Set<string>();
  vi.spyOn(publicApi, 'fetchApplicationApiPublication').mockImplementation(
    async (id) => {
      if (!published.has(id))
        throw new ApiClientError({ status: 404, message: 'No publication' });
      return publication(id);
    }
  );
  vi.spyOn(publicApi, 'publishApplicationApiVersion').mockImplementation(
    async (id) => {
      published.add(id);
      return publication(id);
    }
  );
});
afterEach(async () => {
  cleanup();
  client.clear();
  vi.restoreAllMocks();
  resetAuthStore();
  window.localStorage.removeItem('1flowbase.ui.locale_preference');
  await appI18n.changeLanguage('en_US');
});

async function mount() {
  const root = createRootRoute();
  const history = createMemoryHistory({
    initialEntries: ['/settings/applications']
  });
  const list = createRoute({
    getParentRoute: () => root,
    path: '/settings/applications',
    component: () => (
      // The list uses a normal anchor. Bridge its actual href to jsdom's memory history.
      <div
        onClick={(event) => {
          const link = (event.target as Element).closest('a');
          if (link) {
            event.preventDefault();
            history.push(link.pathname);
          }
        }}
      >
        <ApplicationManagementPanel />
      </div>
    )
  });
  const sections = (['orchestration', 'api', 'logs'] as const).map(
    (section) => {
      const route = createRoute({
        getParentRoute: () => root,
        path: `/applications/$applicationId/${section}`,
        component: () => {
          const { applicationId } = route.useParams();
          return (
            <ApplicationDetailPage
              applicationId={applicationId}
              requestedSectionKey={section}
            />
          );
        }
      });
      return route;
    }
  );
  const router = createRouter({
    routeTree: root.addChildren([list, ...sections]),
    history
  });
  await router.load();
  await renderReactFlowSceneSettled(
    <AppProviders queryClient={client}>
      <App>
        <RouterProvider router={router} />
      </App>
    </AppProviders>,
    { withProviders: false }
  );
  return history;
}

async function click(element: HTMLElement) {
  await act(async () => {
    fireEvent.click(element);
  });
}

async function selectWorkflow(id: string) {
  // Compute the accessible name only for the matching row, not the entire table.
  const name = await screen.findByText(`Workflow ${id}`);
  const row = name.closest<HTMLElement>('tr, [role="row"]')!;
  expect(row).toHaveRole('row');
  expect(row).toHaveAccessibleName(new RegExp(`Workflow ${id}`));
  await click(within(row).getByRole('link', { name: /查\s*看/ }));
  const editor = await screen.findByRole(
    'region',
    {
      name: `Workflow ${id} workflow editor`
    },
    { timeout: 4000 }
  );
  expect(await within(editor).findByText(`Start ${id}`)).toBeVisible();
  expect(
    screen.queryByText(`Start ${id === 'A' ? 'B' : 'A'}`)
  ).not.toBeInTheDocument();
}

function workflowAction(name: string) {
  const toolbar = screen.getByRole('region', { name: 'Workflow 操作栏' });
  return within(toolbar).getByRole('button', { name });
}

async function openMenu() {
  await click(workflowAction('更多发布操作'));
  const revert = await screen.findByRole('menuitem', { name: '退回草稿' });
  return revert.closest<HTMLElement>('[role=menu]')!;
}
async function publish(id: string) {
  await click(workflowAction('发布'));
  await waitFor(() =>
    expect(publicApi.publishApplicationApiVersion).toHaveBeenCalledWith(
      id,
      mapping(id),
      'csrf-token'
    )
  );
}

test('member publishes A without leaving its canvas, opens the published operation, switches to B logs and returns to A', async () => {
  const history = await mount();
  await selectWorkflow('A');
  await publish('A');
  expect(
    await screen.findByText(/「Workflow A」已发布.*更多发布操作/)
  ).toBeVisible();
  const menu = await openMenu();
  const api = await within(menu).findByRole('link', { name: '查看已发布 API' });
  expect(history.location.pathname).toBe('/applications/A/orchestration');
  expect(within(menu).getByRole('menuitem', { name: '退回草稿' })).toHaveAttribute(
    'aria-disabled',
    'true'
  );
  await click(api);
  expect(
    await screen.findByText('published_workflow_operation:A')
  ).toBeVisible();
  expect(screen.getByText('/api/ex/orders/{id}')).toBeVisible();
  expect(history.location.pathname).toBe('/applications/A/api');
  await click(screen.getByRole('link', { name: '工作流' }));
  expect(await screen.findByText('Start A')).toBeVisible();
  await act(async () => history.go(-3));
  await selectWorkflow('B');
  expect(within(await openMenu()).queryByRole('link')).not.toBeInTheDocument();
  await click(workflowAction('更多发布操作'));
  await publish('B');
  await click(
    await within(await openMenu()).findByRole('link', { name: '查看运行日志' })
  );
  expect(
    await screen.findByRole('button', { name: '刷新日志' }, { timeout: 4000 })
  ).toBeVisible();
  await waitFor(() =>
    expect(runtime.fetchApplicationRuns).toHaveBeenCalledWith(
      'B',
      expect.anything()
    )
  );
  expect(history.location.pathname).toBe('/applications/B/logs');
  await act(async () => history.go(-2));
  await selectWorkflow('A');
  expect(
    await within(await openMenu()).findByRole('link', { name: '查看已发布 API' })
  ).toHaveAttribute('href', '/applications/A/api');
});

test('a late publish receipt belongs to A even when B is already open', async () => {
  let finish!: (value: ConsoleApplicationApiPublication) => void;
  vi.mocked(publicApi.publishApplicationApiVersion).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    })
  );
  const history = await mount();
  await selectWorkflow('A');
  await publish('A');
  await act(async () => history.back());
  await selectWorkflow('B');
  await act(async () => finish(publication('A')));
  expect(history.location.pathname).toBe('/applications/B/orchestration');
  expect(screen.queryByText(/「Workflow A」已发布/)).not.toBeInTheDocument();
  expect(within(await openMenu()).queryByRole('link')).not.toBeInTheDocument();
  expect(
    client.getQueryData(publicApi.applicationApiPublicationQueryKey('B'))
  ).toBeUndefined();
  expect(
    client.getQueryData(publicApi.applicationApiPublicationQueryKey('A'))
  ).toEqual(publication('A'));
});

test('publishing without the separate publication read grant still offers logs, not an unreadable API', async () => {
  seedConsoleOperationAccessForTests({
    get_application_api_publication: false
  });
  await mount();
  await selectWorkflow('A');
  await publish('A');
  const menu = await openMenu();
  expect(
    await within(menu).findByRole('link', { name: '查看运行日志' })
  ).toHaveAttribute('href', '/applications/A/logs');
  expect(within(menu).queryByRole('link', { name: '查看已发布 API' })).not.toBeInTheDocument();
  expect(publicApi.fetchApplicationApiPublication).not.toHaveBeenCalled();
});
