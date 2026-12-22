import type { ConsoleApplicationCatalog } from '@1flowbase/api-client';

export const applicationKinds: ConsoleApplicationCatalog['kinds'] = [
  {
    value: 'agent_flow',
    label: 'LLM 网关',
    application_type: 'agent_flow',
    workflow_trigger_type: null
  },
  {
    value: 'workflow_schedule',
    label: '定时任务',
    application_type: 'workflow',
    workflow_trigger_type: 'schedule'
  },
  {
    value: 'workflow_event',
    label: '事件触发',
    application_type: 'workflow',
    workflow_trigger_type: 'event'
  },
  {
    value: 'workflow_extension',
    label: 'API 扩展',
    application_type: 'workflow',
    workflow_trigger_type: 'extension'
  },
  {
    value: 'agent_logs',
    label: '日志采集',
    application_type: 'agent_logs',
    workflow_trigger_type: null
  }
];
