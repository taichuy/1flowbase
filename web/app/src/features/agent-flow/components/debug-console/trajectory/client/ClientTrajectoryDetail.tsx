import { useState } from 'react';
import { useInfiniteQuery } from '@tanstack/react-query';
import { Alert, Button, Descriptions, Empty, Spin, Tabs } from 'antd';
import type { ClientTrajectoryStep } from '@1flowbase/api-client';
import type { ConversationLogTraceLoader } from '../../conversation-log-trace-model';
import { i18nText } from '../../../../../../shared/i18n/text';
import { JsonPreviewBlock } from '../../../../../../shared/ui/json-preview/JsonPreviewBlock';
import { DebugMarkdownContent } from '../../conversation/DebugMarkdownContent';
import { sectionLabel } from './presentation';

/** Renders backend-selected sections; never reconstructs protocol facts from Native. */
export function ClientTrajectoryDetail({
  step,
  runId,
  loader,
  nodeRunId,
  onRelated
}: {
  step: ClientTrajectoryStep;
  runId?: string;
  loader: ConversationLogTraceLoader;
  nodeRunId?: string;
  onRelated: (id: string) => void;
}) {
  const [section, setSection] = useState(
    ['system', 'user', 'assistant', 'reasoning'].includes(step.category)
      ? step.available_sections.includes('result')
        ? 'result'
        : step.available_sections.includes('parameters')
          ? 'parameters'
          : 'overview'
      : (step.available_sections[0] ?? 'overview')
  );
  const pages = useInfiniteQuery({
    queryKey: [
      'client-trajectory-section',
      runId ?? step.flow_run_id,
      nodeRunId,
      step.id,
      section
    ],
    enabled: Boolean(
      loader.loadClientTrajectorySection &&
      step.available_sections.includes(section)
    ),
    initialPageParam: undefined as number | undefined,
    queryFn: ({ pageParam }) =>
      loader.loadClientTrajectorySection!(
        (runId ?? step.flow_run_id)!,
        step.id,
        section,
        nodeRunId,
        pageParam
      ),
    getNextPageParam: (page) => page.next_cursor ?? undefined,
    staleTime: 60_000,
    refetchOnWindowFocus: false
  });
  return (
    <div className="provider-trajectory__detail client-trajectory__detail">
      <Descriptions
        size="small"
        column={1}
        items={[
          ...(step.namespace
            ? [
                {
                  key: 'namespace',
                  label: 'namespace',
                  children: step.namespace
                }
              ]
            : []),
          {
            key: 'origin',
            label: i18nText('agentFlow', 'client_trajectory.direction'),
            children:
              step.origin === 'submitted'
                ? i18nText('agentFlow', 'client_trajectory.submitted')
                : i18nText('agentFlow', 'client_trajectory.emitted')
          },
          {
            key: 'protocol',
            label: i18nText('agentFlow', 'client_trajectory.protocol'),
            children: `${step.protocol} · ${step.transport}`
          },
          ...(step.call_id
            ? [{ key: 'call_id', label: 'call_id', children: step.call_id }]
            : []),
          ...(step.response_id
            ? [
                {
                  key: 'response_id',
                  label: 'response_id',
                  children: step.response_id
                }
              ]
            : [])
        ]}
      />
      {step.related_step_id ? (
        <Button
          size="small"
          type="link"
          onClick={() => onRelated(step.related_step_id!)}
        >
          {i18nText('agentFlow', 'client_trajectory.related')}
        </Button>
      ) : null}
      <Tabs
        size="small"
        activeKey={section}
        onChange={setSection}
        items={step.available_sections.map((key) => ({
          key,
          label: sectionLabel(key)
        }))}
      />
      {section === 'raw' ? (
        <p className="client-trajectory__note">
          {i18nText('agentFlow', 'client_trajectory.raw_scope')}
        </p>
      ) : null}
      {section === 'timing' ? (
        <p className="client-trajectory__note">
          {i18nText('agentFlow', 'client_trajectory.timing_scope')}
        </p>
      ) : null}
      {pages.isLoading ? <Spin /> : null}
      {pages.isError ? (
        <Alert
          type="error"
          title={i18nText('agentFlow', 'auto.loading_failed')}
          action={
            <Button onClick={() => void pages.refetch()}>
              {i18nText('agentFlow', 'auto.retry')}
            </Button>
          }
        />
      ) : null}
      {pages.data?.pages.map((page) =>
        page.items.map((item) => (
          <SectionValue
            key={JSON.stringify([step.id, section, item.sequence])}
            value={item.value}
            section={section}
          />
        ))
      )}
      {pages.data && !pages.data.pages.some((page) => page.items.length) ? (
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} />
      ) : null}
      {pages.hasNextPage ? (
        <Button
          loading={pages.isFetchingNextPage}
          onClick={() => void pages.fetchNextPage()}
        >
          {i18nText('agentFlow', 'trajectory.more')}
        </Button>
      ) : null}
    </div>
  );
}
function SectionValue({ value, section }: { value: unknown; section: string }) {
  const title = sectionLabel(section);
  if (
    section === 'raw' &&
    value &&
    typeof value === 'object' &&
    'body' in value &&
    typeof value.body === 'string'
  ) {
    return (
      <section className="client-trajectory__raw-part">
        <Descriptions
          size="small"
          column={1}
          items={[
            {
              key: 'direction',
              label: i18nText('agentFlow', 'client_trajectory.direction'),
              children:
                'direction' in value && value.direction === 'submitted'
                  ? i18nText('agentFlow', 'client_trajectory.submitted')
                  : i18nText('agentFlow', 'client_trajectory.emitted')
            },
            {
              key: 'encoding',
              label: i18nText('agentFlow', 'client_trajectory.encoding'),
              children: 'encoding' in value ? String(value.encoding) : '—'
            },
            {
              key: 'frame_kind',
              label: 'frame_kind',
              children: 'frame_kind' in value ? String(value.frame_kind) : '—'
            }
          ]}
        />
        <JsonPreviewBlock
          title={title}
          value={value}
          rawText={value.body}
          collapsible={false}
          height="420px"
        />
      </section>
    );
  }
  if (typeof value === 'string') {
    return section === 'parameters' ? (
      <pre className="client-trajectory__text">{value}</pre>
    ) : (
      <DebugMarkdownContent content={value} />
    );
  }
  // Typed Responses content parts stay in their original order; non-text parts retain their exact value.
  if (section === 'result' && Array.isArray(value)) {
    return (
      <>
        {value.map((part: unknown, index) =>
          part &&
          typeof part === 'object' &&
          'text' in part &&
          typeof part.text === 'string' ? (
            <DebugMarkdownContent key={index} content={part.text} />
          ) : (
            <JsonPreviewBlock
              key={index}
              title={title}
              value={part}
              collapsible={false}
            />
          )
        )}
      </>
    );
  }
  if (
    (section === 'overview' || section === 'timing' || section === 'usage') &&
    value &&
    typeof value === 'object' &&
    !Array.isArray(value)
  ) {
    return (
      <div className="client-trajectory__fields">
        {Object.entries(value).map(([key, field]) =>
          field !== null && typeof field === 'object' ? (
            <JsonPreviewBlock
              key={key}
              title={key}
              value={field}
              maxAutoHeight={240}
            />
          ) : (
            <dl key={key} className="client-trajectory__scalar">
              <dt>{key}:</dt>
              <dd className="client-trajectory__text">
                {String(field ?? '—')}
              </dd>
            </dl>
          )
        )}
      </div>
    );
  }
  return (
    <JsonPreviewBlock
      title={title}
      value={value}
      collapsible={false}
      height="360px"
    />
  );
}
