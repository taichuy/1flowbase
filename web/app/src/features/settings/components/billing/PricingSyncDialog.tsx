import { useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Flex, Modal, Progress, Typography } from 'antd';
import { i18nText } from '../../../../shared/i18n/text';
import {
  pricingSyncJob,
  settingsPricingRulesQueryKey,
  settingsPricingTargetsQueryKey,
  type ConsolePricingSyncStatus
} from '../../api/billing';

function pricingSyncQueryKey(id: ConsolePricingSyncStatus['job_id'] | undefined) {
  return ['settings', 'billing', 'pricing-sync', id] as const;
}

function finished(job?: ConsolePricingSyncStatus) {
  return job && ['completed', 'failed', 'cancelled'].includes(job.phase);
}

export function usePricingSync(csrf: string | null) {
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const start = useMutation({
    mutationFn: async () => {
      const job = await pricingSyncJob(csrf!, 'start');
      if (!job.job_id) throw new Error('Missing sync job ID');
      return job;
    },
    onSuccess: (job) => {
      client.setQueryData(pricingSyncQueryKey(job.job_id), job);
    },
    retry: false
  });
  const id = start.data?.job_id;
  const queryKey = pricingSyncQueryKey(id);
  const status = useQuery({
    queryKey,
    queryFn: () => pricingSyncJob(csrf!, 'status', id),
    enabled: Boolean(open && csrf && id && !finished(start.data)),
    staleTime: 0,
    refetchInterval: (query) =>
      finished(query.state.data) || query.state.status === 'error'
        ? false
        : 500,
    refetchOnWindowFocus: false,
    retry: 2
  });
  const cancel = useMutation({
    mutationFn: () => pricingSyncJob(csrf!, 'cancel', id),
    retry: false,
    onSuccess: async (job) => {
      await client.cancelQueries({ queryKey });
      client.setQueryData(queryKey, job);
    }
  });
  const job = status.data ?? start.data;
  useEffect(() => {
    if (!finished(job) || !job?.summary) return;
    void client.invalidateQueries({ queryKey: settingsPricingRulesQueryKey });
    void client.invalidateQueries({
      queryKey: settingsPricingTargetsQueryKey({}).slice(0, -1)
    });
  }, [client, job]);
  const active = start.isPending || Boolean(job && !finished(job));
  function begin() {
    if (!csrf) return;
    setOpen(true);
    cancel.reset();
    start.mutate();
  }
  return {
    open,
    active,
    job,
    begin,
    close: () => setOpen(false),
    connectionError: start.isError || status.isError,
    reconnect: () => (id ? void status.refetch() : begin()),
    cancel: () => cancel.mutate(),
    cancelling: cancel.isPending,
    cancelError: cancel.isError
  };
}

function failure(error: ConsolePricingSyncStatus['error']) {
  switch (error) {
    case 'network':
      return i18nText('settingsBilling', 'auto.sync_network');
    case 'invalid':
      return i18nText('settingsBilling', 'auto.sync_invalid');
    case 'conflict':
      return i18nText('settingsBilling', 'auto.sync_conflict');
    case 'cache':
      return i18nText('settingsBilling', 'auto.sync_cache');
    default:
      return i18nText('settingsBilling', 'auto.billing_catalog_sync_failed');
  }
}

export function PricingSyncDialog({
  sync
}: {
  sync: ReturnType<typeof usePricingSync>;
}) {
  const { job, active, connectionError } = sync;
  const phase = job?.phase;
  const retry = job?.retry;
  const canCancel = phase === 'index' || phase === 'downloading';
  const canClose = !active || connectionError;
  const phaseText =
    phase === 'committing'
      ? i18nText('settingsBilling', 'auto.sync_committing')
      : phase === 'cancelling'
        ? i18nText('settingsBilling', 'auto.sync_cancelling')
        : phase === 'downloading'
          ? i18nText('settingsBilling', 'auto.sync_downloading')
          : i18nText('settingsBilling', 'auto.sync_index');
  return (
    <Modal
      open={sync.open}
      title={i18nText('settingsBilling', 'auto.sync_title')}
      closable={canClose}
      keyboard={canClose}
      mask={{ closable: canClose }}
      onCancel={sync.close}
      footer={
        <Flex justify="flex-end" gap={8}>
          {canClose && (
            <Button onClick={sync.close}>
              {i18nText('settingsBilling', 'auto.sync_close')}
            </Button>
          )}
          {canCancel && (
            <Button danger loading={sync.cancelling} onClick={sync.cancel}>
              {i18nText('settingsBilling', 'auto.sync_cancel')}
            </Button>
          )}
          {connectionError && (
            <Button type="primary" onClick={sync.reconnect}>
              {i18nText('settingsBilling', 'auto.sync_reconnect')}
            </Button>
          )}
          {!connectionError && phase === 'failed' && (
            <Button type="primary" onClick={sync.begin}>
              {i18nText('settingsBilling', 'auto.sync_restart')}
            </Button>
          )}
        </Flex>
      }
    >
      <Flex vertical gap={12} aria-live="polite">
        {connectionError ? (
          <Alert
            type="warning"
            showIcon
            title={i18nText('settingsBilling', 'auto.sync_disconnected')}
          />
        ) : (
          active && <Typography.Text>{phaseText}</Typography.Text>
        )}
        {job && job.total_pages > 0 && (
          <div>
            <Typography.Text>
              {i18nText('settingsBilling', 'auto.sync_pages', {
                completed: job.completed_pages,
                total: job.total_pages
              })}
            </Typography.Text>
            <Progress
              percent={Math.floor(
                (100 * job.completed_pages) / job.total_pages
              )}
              status={
                phase === 'failed' ? 'exception' : active ? 'active' : 'normal'
              }
            />
            <Typography.Text type="secondary">
              {i18nText('settingsBilling', 'auto.sync_counts', {
                downloaded: job.downloaded,
                unchanged: job.unchanged
              })}
            </Typography.Text>
          </div>
        )}
        {retry && !connectionError && phase !== 'cancelling' && (
          <Alert
            type="warning"
            showIcon
            title={
              phase === 'failed' || retry.retry_after_ms === null
                ? i18nText('settingsBilling', 'auto.sync_document_failed')
                : i18nText('settingsBilling', 'auto.sync_retry', {
                    ...retry,
                    seconds: retry.retry_after_ms / 1000
                  })
            }
            description={`${retry.document} · ${retry.reason === 'timeout' ? i18nText('settingsBilling', 'auto.sync_timeout') : retry.reason === 'network' ? i18nText('settingsBilling', 'auto.sync_connection') : retry.reason === 'invalid' ? i18nText('settingsBilling', 'auto.sync_invalid') : retry.reason}`}
          />
        )}
        {sync.cancelError && canCancel && (
          <Alert
            type="warning"
            showIcon
            title={i18nText('settingsBilling', 'auto.sync_cancel_error')}
          />
        )}
        {phase === 'cancelled' && (
          <Alert
            showIcon
            type="info"
            title={i18nText('settingsBilling', 'auto.sync_cancelled')}
          />
        )}
        {job?.phase === 'failed' && (
          <Alert showIcon type="error" title={failure(job.error)} />
        )}
        {job?.phase === 'completed' && job.summary && (
          <Alert
            type="success"
            showIcon
            title={i18nText(
              'settingsBilling',
              'auto.billing_catalog_sync_complete'
            )}
            description={i18nText(
              'settingsBilling',
              'auto.billing_catalog_sync_summary',
              { ...job.summary }
            )}
          />
        )}
      </Flex>
    </Modal>
  );
}
