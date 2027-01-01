import CodeOutlined from '@ant-design/icons/es/icons/CodeOutlined';
import DownOutlined from '@ant-design/icons/es/icons/DownOutlined';
import HistoryOutlined from '@ant-design/icons/es/icons/HistoryOutlined';
import IssuesCloseOutlined from '@ant-design/icons/es/icons/IssuesCloseOutlined';
import SaveOutlined from '@ant-design/icons/es/icons/SaveOutlined';
import { Link } from '@tanstack/react-router';
import { Badge, Button, Dropdown, Space, Tag, Tooltip, Typography } from 'antd';
import type { ReactNode } from 'react';

import { i18nText } from '../../../shared/i18n/text';

interface WorkflowOverlayProps {
  applicationId: string;
  applicationName: string;
  publicationTarget: 'api' | 'logs' | null;
  interactionLocked?: boolean;
  autosaveLabel: string;
  autosaveStatus: 'idle' | 'saving' | 'saved' | 'error';
  issueErrorCount: number;
  saveDisabled: boolean;
  saveLoading: boolean;
  testRunAction: ReactNode;
  publishDisabled: boolean;
  publishLoading: boolean;
  revertDisabled?: boolean;
  revertLoading: boolean;
  onOpenEnvironmentVariables: () => void;
  onOpenHistory: () => void;
  onOpenIssues: () => void;
  onSaveDraft: () => void;
  onPublish: () => void;
  onRevertToDraft: () => void;
}

export function WorkflowOverlay({
  applicationId,
  applicationName,
  publicationTarget,
  interactionLocked = false,
  autosaveLabel,
  autosaveStatus,
  issueErrorCount,
  saveDisabled,
  saveLoading,
  testRunAction,
  publishDisabled,
  publishLoading,
  revertDisabled = false,
  revertLoading,
  onOpenEnvironmentVariables,
  onOpenHistory,
  onOpenIssues,
  onSaveDraft,
  onPublish,
  onRevertToDraft
}: WorkflowOverlayProps) {
  const publishMenuLabel = i18nText('workflow', 'auto.more_publish_actions');
  const issuesLabel = i18nText('agentFlow', 'auto.issues');
  const statusTag = {
    idle: { color: 'default', label: i18nText('agentFlow', 'auto.free') },
    saving: { color: 'blue', label: i18nText('agentFlow', 'auto.saving') },
    saved: { color: 'green', label: i18nText('agentFlow', 'auto.saved') },
    error: { color: 'red', label: i18nText('agentFlow', 'auto.save_failed') }
  }[autosaveStatus];

  return (
    <section
      aria-label={i18nText('workflow', 'auto.workflow_action_bar')}
      className="agent-flow-editor__overlay"
    >
      <Space className="agent-flow-editor__overlay-status" size="small">
        <Typography.Text strong>{applicationName}</Typography.Text>
        <Tag color={statusTag.color} variant="filled">
          {statusTag.label}
        </Tag>
      </Space>
      <Space size="small">
        {testRunAction}
        <Badge count={issueErrorCount} size="small">
          <Button
            aria-label={issuesLabel}
            icon={<IssuesCloseOutlined />}
            disabled={interactionLocked}
            onClick={onOpenIssues}
            title={issuesLabel}
          />
        </Badge>
        <Button
          aria-label={i18nText('agentFlow', 'auto.environment_variables')}
          icon={<CodeOutlined />}
          disabled={interactionLocked}
          onClick={onOpenEnvironmentVariables}
          title={i18nText('agentFlow', 'auto.environment_variables')}
        />
        <Tooltip title={autosaveLabel}>
          <Button
            aria-label={i18nText('agentFlow', 'auto.save')}
            disabled={saveDisabled}
            icon={<SaveOutlined />}
            loading={saveLoading}
            onClick={onSaveDraft}
          />
        </Tooltip>
        <Space.Compact>
          <Button
            autoInsertSpace={false}
            type="primary"
            disabled={publishDisabled}
            loading={publishLoading}
            onClick={onPublish}
          >
            {i18nText('agentFlow', 'auto.publish')}
          </Button>
          <Dropdown
            trigger={['click']}
            menu={{
              items: [
                publicationTarget && !interactionLocked && !revertLoading
                  ? {
                      key: 'view_publication',
                      label:
                        publicationTarget === 'api' ? (
                          <Link
                            to="/applications/$applicationId/api"
                            params={{ applicationId }}
                          >
                            {i18nText('workflow', 'auto.view_published_api')}
                          </Link>
                        ) : (
                          <Link
                            to="/applications/$applicationId/logs"
                            params={{ applicationId }}
                            search={{ run_id: undefined, view: undefined }}
                          >
                            {i18nText('workflow', 'auto.view_run_logs')}
                          </Link>
                        )
                    }
                  : null,
                {
                  key: 'revert_to_draft',
                  label: i18nText('applications', 'auto.revert_to_draft'),
                  disabled: revertDisabled || !publicationTarget,
                  onClick: onRevertToDraft
                }
              ]
            }}
          >
            <Button
              aria-label={publishMenuLabel}
              title={publishMenuLabel}
              autoInsertSpace={false}
              type="primary"
              icon={<DownOutlined />}
              loading={revertLoading}
            />
          </Dropdown>
        </Space.Compact>
        <Button
          aria-label={i18nText('agentFlow', 'auto.historical_version')}
          icon={<HistoryOutlined />}
          disabled={interactionLocked}
          onClick={onOpenHistory}
          title={i18nText('agentFlow', 'auto.historical_version')}
        />
      </Space>
    </section>
  );
}
