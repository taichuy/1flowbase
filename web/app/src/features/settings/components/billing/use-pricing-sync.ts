import { useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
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
