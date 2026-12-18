import { useState } from 'react';
import { Alert, Button, Modal } from 'antd';
import { useTranslation } from 'react-i18next';
import type { ApplicationLogsRepriceResult } from '@1flowbase/api-client';
import { repriceApplicationLogs } from '../../../api/log-reprice';

export function AgentLogsRepriceButton({
  applicationId,
  csrfToken,
  onFinished
}: {
  applicationId: string;
  csrfToken: string | null;
  onFinished: () => Promise<void>;
}) {
  const { t } = useTranslation('applications');
  const [state, setState] = useState<
    'closed' | 'confirm' | 'pending' | 'error' | ApplicationLogsRepriceResult
  >('closed');
  const pending = state === 'pending';
  const result = typeof state === 'object' ? state : null;
  const partial =
    result &&
    (result.unmatched_events > 0 ||
      result.incomplete_events > 0 ||
      result.skipped_events > 0);
  async function submit() {
    if (!csrfToken || state !== 'confirm') return;
    setState('pending');
    try {
      setState(await repriceApplicationLogs(applicationId, csrfToken));
    } catch {
      setState('error');
    } finally {
      await onFinished();
    }
  }
  return (
    <>
      <Button disabled={!csrfToken} onClick={() => setState('confirm')}>
        {t('auto.reprice')}
      </Button>
      <Modal
        title={t('auto.reprice')}
        open={state !== 'closed'}
        onCancel={() => {
          if (!pending) setState('closed');
        }}
        closable={!pending}
        cancelButtonProps={{ disabled: pending }}
        confirmLoading={pending}
        okButtonProps={{ disabled: !csrfToken }}
        okText={t('auto.reprice_confirm')}
        onOk={submit}
        footer={result || state === 'error' ? null : undefined}
      >
        {result ? (
          <Alert
            type={partial ? 'warning' : 'success'}
            showIcon
            title={t('auto.reprice_counts', { ...result })}
            description={partial ? t('auto.reprice_partial') : undefined}
          />
        ) : state === 'error' ? (
          <Alert type="error" showIcon title={t('auto.reprice_error')} />
        ) : (
          t('auto.reprice_scope')
        )}
      </Modal>
    </>
  );
}
