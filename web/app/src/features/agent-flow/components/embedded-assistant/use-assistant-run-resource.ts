import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

interface RunResourceOptions<Value> {
  applicationId: string;
  runId: string | null | undefined;
  enabled?: boolean;
  refresh?: string;
  load: (applicationId: string, runId: string) => Promise<Value>;
}

/** Keeps same-visit data while refreshing without letting a previous visit publish. */
export function useAssistantRunResource<Value>({
  applicationId,
  runId,
  enabled = true,
  refresh,
  load
}: RunResourceOptions<Value>) {
  const visit = useMemo(
    () => ({ applicationId, runId, enabled }),
    [applicationId, runId, enabled]
  );
  const request = useMemo(() => ({ visit, refresh, load }), [visit, refresh, load]);
  const active = useRef<typeof request | null>(null);
  const [receipt, setReceipt] = useState<{
    request: typeof request;
    value: Value | null;
    failed: boolean;
  } | null>(null);

  useLayoutEffect(() => {
    active.current = request;
    return () => {
      active.current = null;
    };
  }, [request]);

  useEffect(() => {
    const { applicationId, runId, enabled } = request.visit;
    if (!enabled || !applicationId || !runId) return;
    let disposed = false;
    void request.load(applicationId, runId).then(
      (value) => {
        if (!disposed && active.current === request) {
          setReceipt({ request, value, failed: false });
        }
      },
      () => {
        if (!disposed && active.current === request) {
          setReceipt((previous) => ({
            request,
            value: previous?.request.visit === request.visit ? previous.value : null,
            failed: true
          }));
        }
      }
    );
    return () => {
      disposed = true;
    };
  }, [request]);

  const current = receipt?.request.visit === visit ? receipt : null;
  const settled = current?.request === request;
  return {
    value: current?.value ?? null,
    loading: Boolean(enabled && applicationId && runId && !settled),
    failed: settled && current.failed
  };
}
