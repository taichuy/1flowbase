import { Alert, Form, Input, Select } from 'antd';
import type { UseQueryResult } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { findApplicationKind } from '../../api/applications';
import { WorkflowEventTriggerFields } from '../WorkflowEventTriggerFields';
import { WorkflowExtensionFields } from './WorkflowExtensionFields';
import { WorkflowScheduleFields } from './WorkflowScheduleFields';
import type {
  fetchApplicationCatalog,
  fetchApplicationDetail
} from '../../api/applications';
import type { fetchApplicationApiMapping } from '../../api/public-api';
import type { getStartInputFields } from '../../../agent-flow/lib/variables/start-node-variables';
import type { fetchOrchestrationState } from '../../../agent-flow/api/orchestration';

type OrchestrationNode = Awaited<
  ReturnType<typeof fetchOrchestrationState>
>['draft']['document']['graph']['nodes'][number];

export interface ApplicationFormFieldsProps {
  isEdit: boolean;
  catalogQuery: UseQueryResult<
    Awaited<ReturnType<typeof fetchApplicationCatalog>>
  >;
  application: Awaited<ReturnType<typeof fetchApplicationDetail>> | null;
  extension:
    | Awaited<ReturnType<typeof fetchApplicationApiMapping>>['extension']
    | null;
  extensionContract: {
    requestFields: ReturnType<typeof getStartInputFields>;
    responseFields: NonNullable<OrchestrationNode['outputs']>;
  };
  timezoneOptions: Array<{ value: string; label: string }>;
  triggerLoadFailed: boolean;
}

export function ApplicationFormFields({
  isEdit,
  catalogQuery,
  application,
  extension,
  extensionContract,
  timezoneOptions,
  triggerLoadFailed
}: ApplicationFormFieldsProps) {
  const { t } = useTranslation('applications');
  const kind = Form.useWatch('kind');
  const selected =
    isEdit && application
      ? findApplicationKind(catalogQuery.data, application)
      : catalogQuery.data?.kinds.find((option) => option.value === kind);
  const triggerType = selected?.workflow_trigger_type;
  return (
    <>
      {isEdit ? (
        <Form.Item label={t('auto.type')} htmlFor="readonly_application_type">
          <Input
            id="readonly_application_type"
            readOnly
            value={selected?.label ?? ''}
          />
        </Form.Item>
      ) : (
        <Form.Item
          label={t('auto.type')}
          name="kind"
          rules={[{ required: true }]}
        >
          <Select options={catalogQuery.data?.kinds} />
        </Form.Item>
      )}

      {triggerType === 'extension' ? (
        <WorkflowExtensionFields
          isEdit={isEdit}
          extension={extension}
          extensionContract={extensionContract}
        />
      ) : null}

      {triggerType === 'schedule' ? (
        <WorkflowScheduleFields
          isEdit={isEdit}
          timezoneOptions={timezoneOptions}
          extensionContract={extensionContract}
        />
      ) : null}

      {triggerType === 'event' ? (
        <WorkflowEventTriggerFields fields={extensionContract.requestFields} />
      ) : null}

      {triggerLoadFailed ? (
        <Alert type="error" showIcon title={t('auto.trigger_load_failed')} />
      ) : null}

      <Form.Item
        label={t('auto.name')}
        name="name"
        rules={[{ required: true, message: t('auto.name_required') }]}
      >
        <Input maxLength={64} />
      </Form.Item>
      <Form.Item label={t('auto.description')} name="description">
        <Input.TextArea rows={3} maxLength={240} />
      </Form.Item>
      <Form.Item label={t('auto.tags')} name="tag_ids">
        <Select
          mode="multiple"
          options={(catalogQuery.data?.tags ?? []).map((tag) => ({
            value: tag.id,
            label: tag.name
          }))}
        />
      </Form.Item>
    </>
  );
}
