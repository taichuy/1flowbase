import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../../../shared/i18n/text';
import LeftOutlined from '@ant-design/icons/es/icons/LeftOutlined';
import RightOutlined from '@ant-design/icons/es/icons/RightOutlined';
import { FixedHeightModal } from '../../../../../../shared/ui/fixed-height-modal/FixedHeightModal';
import { Alert, Button, Segmented, Space, Spin, Steps } from 'antd';
import { TOOL_FORM_STEPS } from '../tool-editor-model';
import {
  McpToolEditorForm,
  type McpToolEditorSession
} from './McpToolEditorForm';

export function McpToolEditorModal({
  editor,
  canWrite
}: {
  editor: McpToolEditorSession;
  canWrite: () => boolean;
}) {
  const {
    form,
    modalOpen,
    editingToolId,
    toolDetailLoading,
    toolDetailError,
    step,
    closeToolModal,
    setStep,
    saveToolMutation,
    toolStepIndex,
    previousToolStep,
    nextToolStep
  } = editor;
  const { t } = useTranslation('settingsMcpManagement');
  const stepLabels: Record<string, string> = {
    basic: i18nText('settings', 'auto.basic_information'),
    interface: t('auto.tool_step_interface'),
    input: t('auto.input_mapping'),
    output: t('auto.output_mapping'),
    debug: t('auto.tool_step_debug')
  };
  return (
    <FixedHeightModal
      width="70vw"
      resizable
      className="mcp-management__tool-modal"
      open={modalOpen}
      title={
        editingToolId
          ? i18nText('settings', canWrite() ? 'auto.edit' : 'auto.view')
          : i18nText('settings', 'auto.new')
      }
      onCancel={closeToolModal}
      onOk={() => form.submit()}
      confirmLoading={saveToolMutation.isPending}
      footer={
        <Space wrap>
          {previousToolStep ? (
            <Button
              icon={<LeftOutlined />}
              disabled={saveToolMutation.isPending || toolDetailLoading}
              onClick={() => setStep(previousToolStep.value)}
            >
              {t('auto.previous_step')}
            </Button>
          ) : null}
          {nextToolStep ? (
            <Button
              icon={<RightOutlined />}
              disabled={saveToolMutation.isPending || toolDetailLoading}
              onClick={() => setStep(nextToolStep.value)}
            >
              {t('auto.next_step')}
            </Button>
          ) : null}
          <Button
            aria-label={i18nText('settings', 'auto.cancel')}
            onClick={closeToolModal}
          >
            {i18nText('settings', 'auto.cancel')}
          </Button>
          <Button
            aria-label={i18nText('settings', 'auto.save')}
            type="primary"
            disabled={!canWrite() || toolDetailLoading || toolDetailError}
            loading={saveToolMutation.isPending}
            onClick={() => form.submit()}
          >
            {i18nText('settings', 'auto.save')}
          </Button>
        </Space>
      }
      bodyHeader={
        <>
          <Steps
            size="small"
            current={toolStepIndex}
            items={TOOL_FORM_STEPS.map((entry) => ({
              title: stepLabels[entry.value]
            }))}
          />
          <Segmented
            block
            className="mcp-management__segmented"
            value={step}
            options={TOOL_FORM_STEPS.map((entry) => ({
              label: stepLabels[entry.value],
              value: entry.value
            }))}
            onChange={(value) => setStep(String(value))}
          />
        </>
      }
    >
      {toolDetailError ? (
        <Alert
          type="error"
          title={i18nText('settings', 'auto.mcp_load_failed')}
        />
      ) : toolDetailLoading ? (
        <Spin />
      ) : (
        <McpToolEditorForm editor={editor} canWrite={canWrite} />
      )}
    </FixedHeightModal>
  );
}
