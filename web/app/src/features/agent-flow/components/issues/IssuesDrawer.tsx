import { Button, Space, Tag, Typography } from 'antd';

import type { AgentFlowIssue } from '../../lib/validate-document';
import { i18nText } from '../../../../shared/i18n/text';
import { ResizableDrawer } from '../../../../shared/ui/resizable-drawer/ResizableDrawer';
import '../../../../shared/ui/structured-list/structured-list.css';
import './issues-drawer.css';

interface IssuesDrawerProps {
  open: boolean;
  onClose: () => void;
  issues: AgentFlowIssue[];
  onSelectIssue: (issue: AgentFlowIssue) => void;
}

export function IssuesDrawer({
  open,
  onClose,
  issues,
  onSelectIssue
}: IssuesDrawerProps) {
  return (
    <ResizableDrawer
      open={open}
      title="Issues"
      resizeLabel={i18nText('agentFlow', 'auto.adjust_issues_drawer_width')}
      defaultWidth={480}
      onClose={onClose}
    >
      {issues.length > 0 ? (
        <ul className="structured-list__items">
          {issues.map((issue, index) => (
            <li
              className="structured-list__item"
              key={`${issue.sectionKey ?? 'issue'}-${index}`}
            >
              <div className="structured-list__meta issues-drawer__entry">
                <Button
                  className="issues-drawer__title"
                  type="link"
                  onClick={() => onSelectIssue(issue)}
                >
                  {issue.title}
                </Button>
                <Space size={8} wrap>
                  <Tag color={issue.level === 'error' ? 'red' : 'gold'}>
                    {issue.level === 'error'
                      ? i18nText('agentFlow', 'auto.error')
                      : i18nText('agentFlow', 'auto.warning')}
                  </Tag>
                  {issue.sectionKey ? <Tag>{issue.sectionKey}</Tag> : null}
                </Space>
                {issue.message !== issue.title ? (
                  <Typography.Text
                    className="issues-drawer__message"
                    type="secondary"
                  >
                    {issue.message}
                  </Typography.Text>
                ) : null}
              </div>
            </li>
          ))}
        </ul>
      ) : (
        <div className="structured-list__empty">
          {i18nText('agentFlow', 'auto.static_issues_draft')}
        </div>
      )}
    </ResizableDrawer>
  );
}
