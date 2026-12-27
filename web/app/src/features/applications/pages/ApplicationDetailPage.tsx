import { retryRouteModule } from '../../../app/bootstrap/route-module';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Navigate } from '@tanstack/react-router';
import { Result } from 'antd';
import { Suspense, useCallback, useLayoutEffect, type ReactNode } from 'react';
import { lazyRetry as lazy } from '../../../app/bootstrap/lazy-retry';
import { useTranslation } from 'react-i18next';

import { ApiClientError } from '@1flowbase/api-client';
import { ensureApplicationNamespaces } from '../../../shared/i18n/app-i18n';
import { LoadingState } from '../../../shared/ui/loading-state/LoadingState';
import { PermissionDeniedState } from '../../../shared/ui/PermissionDeniedState';
import { SectionPageLayout } from '../../../shared/ui/section-page-layout/SectionPageLayout';
import {
  applicationCatalogQueryKey,
  fetchApplicationCatalog,
  findApplicationKind,
  applicationDetailQueryKey,
  fetchApplicationDetail
} from '../api/applications';
import { ApplicationSectionState } from '../components/ApplicationSectionState';
import {
  getApplicationSections,
  type ApplicationSectionKey
} from '../lib/application-sections';
import './workflow-application-page.css';
import { useAssistantRefreshTarget } from '../../../app-shell/assistant-client-tools/context';

const AgentFlowEditorPage = lazy(() =>
  import('../../agent-flow/pages/AgentFlowEditorPage')
    .catch(
      retryRouteModule(
        import.meta.url,
        '../../agent-flow/pages/AgentFlowEditorPage'
      )
    )
    .then((module) => ({
      default: module.AgentFlowEditorPage
    }))
);
const WorkflowEditorPage = lazy(() =>
  import('../../workflow/pages/WorkflowEditorPage')
    .catch(
      retryRouteModule(
        import.meta.url,
        '../../workflow/pages/WorkflowEditorPage'
      )
    )
    .then((module) => ({
      default: module.WorkflowEditorPage
    }))
);
const ApplicationLogsPage = lazy(() =>
  import('./ApplicationLogsPage')
    .catch(retryRouteModule(import.meta.url, './ApplicationLogsPage'))
    .then((module) => ({
      default: module.ApplicationLogsPage
    }))
);
const ApplicationApiPage = lazy(() =>
  import('./ApplicationApiPage')
    .catch(retryRouteModule(import.meta.url, './ApplicationApiPage'))
    .then((module) => ({
      default: module.ApplicationApiPage
    }))
);
const ApplicationCollectorPage = lazy(() =>
  import('./ApplicationCollectorPage')
    .catch(retryRouteModule(import.meta.url, './ApplicationCollectorPage'))
    .then((module) => ({
      default: module.ApplicationCollectorPage
    }))
);
const WorkflowExtensionApiPage = lazy(() =>
  import('./WorkflowExtensionApiPage')
    .catch(retryRouteModule(import.meta.url, './WorkflowExtensionApiPage'))
    .then((module) => ({
      default: module.WorkflowExtensionApiPage
    }))
);
const ApplicationMonitoringPage = lazy(() =>
  import('./ApplicationMonitoringPage')
    .catch(retryRouteModule(import.meta.url, './ApplicationMonitoringPage'))
    .then((module) => ({
      default: module.ApplicationMonitoringPage
    }))
);
const ApplicationStatisticsPage = lazy(() =>
  Promise.all([
    import('./ApplicationStatisticsPage').catch(
      retryRouteModule(import.meta.url, './ApplicationStatisticsPage')
    ),
    ensureApplicationNamespaces(['settings'])
  ]).then(([module]) => ({
    default: module.ApplicationStatisticsPage
  }))
);

function ApplicationSectionFallback() {
  return <LoadingState compact />;
}

function ApplicationSectionBoundary({ children }: { children: ReactNode }) {
  return (
    <Suspense fallback={<ApplicationSectionFallback />}>{children}</Suspense>
  );
}

export function ApplicationDetailPage({
  applicationId,
  requestedSectionKey
}: {
  applicationId: string;
  requestedSectionKey: ApplicationSectionKey;
}) {
  const { t } = useTranslation('applications');
  const queryClient = useQueryClient();
  const refreshCurrentSection = useCallback(
    () =>
      queryClient.invalidateQueries({
        predicate: (query) => query.queryKey.includes(applicationId),
        refetchType: 'active'
      }),
    [applicationId, queryClient]
  );
  useAssistantRefreshTarget(
    'application.current_section',
    refreshCurrentSection
  );
  const detailQuery = useQuery({
    queryKey: applicationDetailQueryKey(applicationId),
    queryFn: () => fetchApplicationDetail(applicationId)
  });

  useLayoutEffect(() => {
    if (
      detailQuery.isSuccess &&
      performance.getEntriesByName('1flowbase:RouteDataReady').length === 0
    ) {
      performance.mark('1flowbase:RouteDataReady');
    }
  }, [detailQuery.isSuccess]);

  const catalogQuery = useQuery({
    queryKey: applicationCatalogQueryKey,
    queryFn: fetchApplicationCatalog,
    enabled: detailQuery.isSuccess,
    retry: false
  });
  if (detailQuery.isPending) {
    return <LoadingState />;
  }

  if (detailQuery.isError) {
    const error = detailQuery.error;

    if (error instanceof ApiClientError && error.status === 403) {
      return <PermissionDeniedState />;
    }

    if (error instanceof ApiClientError && error.status === 404) {
      return <Result status="404" title={t('auto.application_not_found')} />;
    }

    return <Result status="error" title={t('auto.application_load_failed')} />;
  }

  const application = detailQuery.data;
  const kind = findApplicationKind(catalogQuery.data, application);
  if (
    application.application_type === 'agent_logs' &&
    (requestedSectionKey === 'orchestration' ||
      requestedSectionKey === 'monitoring')
  ) {
    return (
      <Navigate
        to="/applications/$applicationId/logs"
        params={{ applicationId }}
        search={{ run_id: undefined, view: undefined }}
        replace
      />
    );
  }
  const isWorkflow = application.application_type === 'workflow';

  if (
    requestedSectionKey === 'api' &&
    application.sections.api.status === 'unavailable'
  ) {
    return (
      <Navigate
        to="/applications/$applicationId/orchestration"
        params={{ applicationId }}
        replace
      />
    );
  }

  const content =
    requestedSectionKey === 'collector' &&
    application.application_type === 'agent_logs' ? (
      <ApplicationSectionBoundary>
        <ApplicationCollectorPage applicationId={applicationId} />
      </ApplicationSectionBoundary>
    ) : requestedSectionKey === 'orchestration' ? (
      isWorkflow ? (
        <div className="workflow-orchestration-page">
          <ApplicationSectionBoundary>
            <WorkflowEditorPage
              applicationId={applicationId}
              applicationName={application.name}
              workflowTriggerType={application.workflow_trigger_type}
            />
          </ApplicationSectionBoundary>
        </div>
      ) : (
        <ApplicationSectionBoundary>
          <AgentFlowEditorPage
            applicationId={applicationId}
            applicationName={application.name}
          />
        </ApplicationSectionBoundary>
      )
    ) : requestedSectionKey === 'logs' ? (
      <ApplicationSectionBoundary>
        <ApplicationLogsPage
          applicationId={applicationId}
          applicationType={application.application_type}
        />
      </ApplicationSectionBoundary>
    ) : requestedSectionKey === 'api' ? (
      <ApplicationSectionBoundary>
        {isWorkflow ? (
          <WorkflowExtensionApiPage application={application} />
        ) : (
          <ApplicationApiPage application={application} />
        )}
      </ApplicationSectionBoundary>
    ) : requestedSectionKey === 'monitoring' ? (
      <ApplicationSectionBoundary>
        <ApplicationMonitoringPage applicationId={applicationId} />
      </ApplicationSectionBoundary>
    ) : requestedSectionKey === 'statistics' ? (
      <ApplicationSectionBoundary>
        <ApplicationStatisticsPage applicationId={applicationId} />
      </ApplicationSectionBoundary>
    ) : (
      <ApplicationSectionState
        application={application}
        sectionKey={requestedSectionKey}
      />
    );

  return (
    <SectionPageLayout
      pageTitle={kind ? `${application.name} · ${kind.label}` : application.name}
      navItems={getApplicationSections(applicationId, t, application)}
      activeKey={requestedSectionKey}
      contentWidth={requestedSectionKey === 'orchestration' ? 'full' : 'wide'}
      heightMode={
        requestedSectionKey === 'logs' || requestedSectionKey === 'api'
          ? 'viewport'
          : 'natural'
      }
    >
      {content}
    </SectionPageLayout>
  );
}
