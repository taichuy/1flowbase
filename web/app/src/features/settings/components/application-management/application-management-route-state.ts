import type {
  ConsoleApplicationType,
  ConsoleWorkflowTriggerType
} from '@1flowbase/api-client';

export interface ApplicationManagementRouteState {
  page: number;
  pageSize: number;
  application_type?: ConsoleApplicationType;
  workflow_trigger_type?: ConsoleWorkflowTriggerType;
  publication_status?: 'published' | 'unpublished' | 'not_applicable';
  created_by?: string;
  tag_id?: string;
  keyword?: string;
  sort: string;
}

export const APPLICATION_MANAGEMENT_DEFAULT_SORT = 'updated_at:desc';

export const APPLICATION_PAGE_SIZES = [10, 20, 50, 100];

function optionalSearchValue(search: URLSearchParams, key: string) {
  const value = search.get(key)?.trim();
  return value ? value : undefined;
}

export function readApplicationManagementRouteState(): ApplicationManagementRouteState {
  const search = new URLSearchParams(window.location.search);
  const parsedPage = Number.parseInt(search.get('page') ?? '1', 10);
  const pageSize = Number(search.get('page_size'));
  const applicationType = search.get('application_type');
  const trigger = search.get('workflow_trigger_type');
  const publicationStatus = search.get('publication_status');

  return {
    pageSize: APPLICATION_PAGE_SIZES.includes(pageSize) ? pageSize : 20,
    page: Number.isFinite(parsedPage) && parsedPage > 0 ? parsedPage : 1,
    application_type:
      applicationType === 'agent_flow' ||
      applicationType === 'workflow' ||
      applicationType === 'agent_logs'
        ? applicationType
        : undefined,
    workflow_trigger_type:
      applicationType === 'workflow' &&
      (trigger === 'schedule' || trigger === 'event' || trigger === 'extension')
        ? trigger
        : undefined,
    publication_status:
      publicationStatus === 'published' ||
      publicationStatus === 'unpublished' ||
      publicationStatus === 'not_applicable'
        ? publicationStatus
        : undefined,
    created_by: optionalSearchValue(search, 'created_by'),
    tag_id: optionalSearchValue(search, 'tag_id'),
    keyword: optionalSearchValue(search, 'keyword'),
    sort:
      optionalSearchValue(search, 'sort') ?? APPLICATION_MANAGEMENT_DEFAULT_SORT
  };
}

export function pushApplicationManagementRouteState(
  state: ApplicationManagementRouteState
) {
  const search = new URLSearchParams();
  if (state.pageSize !== 20) search.set('page_size', String(state.pageSize));
  if (state.page > 1) search.set('page', String(state.page));
  if (state.application_type)
    search.set('application_type', state.application_type);
  if (state.workflow_trigger_type)
    search.set('workflow_trigger_type', state.workflow_trigger_type);
  if (state.publication_status)
    search.set('publication_status', state.publication_status);
  if (state.created_by) search.set('created_by', state.created_by);
  if (state.tag_id) search.set('tag_id', state.tag_id);
  if (state.keyword) search.set('keyword', state.keyword);
  if (state.sort !== APPLICATION_MANAGEMENT_DEFAULT_SORT)
    search.set('sort', state.sort);
  const query = search.toString();
  const nextPath = `${window.location.pathname}${query ? `?${query}` : ''}${window.location.hash}`;

  window.history.pushState({}, '', nextPath);
}
