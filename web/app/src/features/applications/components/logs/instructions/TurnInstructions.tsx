import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import {
  Alert,
  App,
  Button,
  Collapse,
  Flex,
  Radio,
  Spin,
  Typography
} from 'antd';
import { useTranslation } from 'react-i18next';
import { copyTextToClipboard } from '../../../../../shared/ui/clipboard/copy-text';
import { fetchApplicationLogRecordInstructions } from '../../../api/trajectory';

type Props = { applicationId: string; recordId: string };

export function TurnInstructions(props: Props) {
  const { t } = useTranslation('applications');
  return (
    <Collapse
      ghost
      size="small"
      destroyOnHidden
      items={[
        {
          key: props.recordId,
          label: t('auto.instructions'),
          children: <InstructionList {...props} />
        }
      ]}
    />
  );
}

function InstructionList({ applicationId, recordId }: Props) {
  const { t } = useTranslation('applications');
  const { message } = App.useApp();
  const [all, setAll] = useState(false);
  const query = useQuery({
    queryKey: ['application-log-instructions', applicationId, recordId],
    queryFn: () =>
      fetchApplicationLogRecordInstructions(applicationId, recordId),
    retry: false,
    gcTime: 0
  });
  if (query.isPending) return <Spin size="small" />;
  if (query.isError)
    return (
      <Alert
        type="error"
        title={t('auto.instructions_error')}
        action={
          <Button size="small" onClick={() => void query.refetch()}>
            {t('auto.instructions_retry')}
          </Button>
        }
      />
    );
  const visible = all
    ? query.data.items
    : query.data.items.filter((item) => item.record_id === recordId);
  async function copy() {
    try {
      await copyTextToClipboard(
        visible.map((item) => item.content).join('\n\n')
      );
      message.success(t('auto.instructions_copied'));
    } catch {
      message.error(t('auto.copy_failed'));
    }
  }
  const kinds = {
    base: t('auto.instructions_base'),
    system: t('auto.instructions_system'),
    developer: t('auto.instructions_developer'),
    project: t('auto.instructions_project'),
    environment: t('auto.instructions_environment'),
    context: t('auto.instructions_context')
  };
  return (
    <Flex vertical gap="small">
      <Typography.Text type="secondary">
        {t('auto.instructions_note')}
      </Typography.Text>
      <Flex wrap gap="small">
        <Radio.Group
          size="small"
          value={all}
          onChange={(event) => setAll(event.target.value)}
        >
          <Radio.Button value={false}>
            {t('auto.instructions_turn')}
          </Radio.Button>
          <Radio.Button value={true}>{t('auto.instructions_all')}</Radio.Button>
        </Radio.Group>
        <Button size="small" disabled={!visible.length} onClick={copy}>
          {t('auto.instructions_copy')}
        </Button>
      </Flex>
      {!visible.length && (
        <Typography.Text type="secondary">
          {t('auto.instructions_empty')}
        </Typography.Text>
      )}
      {visible.map((item, index) => (
        <div key={`${item.record_id}:${item.sequence}:${index}`}>
          <Typography.Text strong>{kinds[item.kind]}</Typography.Text>
          <div style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
            {item.content}
          </div>
        </div>
      ))}
    </Flex>
  );
}
