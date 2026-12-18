import FileTextOutlined from '@ant-design/icons/es/icons/FileTextOutlined';
import RightOutlined from '@ant-design/icons/es/icons/RightOutlined';
import { Tag, Typography } from 'antd';
import { useState } from 'react';

import { i18nText } from '../../../../../shared/i18n/text';
import type { AgentFlowAnswerSnapshot } from '../../../api/runtime';
import {
  RuntimeDebugPayloadBlock,
  type RuntimeDebugArtifactBatchLoader
} from '../../detail/last-run/runtime-debug-payload';

function snapshotPayload(snapshot: AgentFlowAnswerSnapshot) {
  return Object.keys(snapshot.outputPayload).length > 0
    ? snapshot.outputPayload
    : { answer: snapshot.text };
}

export function AnswerSnapshotTrace({
  snapshot,
  onLoadArtifact,
  onLoadArtifacts
}: {
  snapshot: AgentFlowAnswerSnapshot;
  onLoadArtifact?: (artifactRef: string) => Promise<unknown>;
  onLoadArtifacts?: RuntimeDebugArtifactBatchLoader;
}) {
  const title = i18nText('agentFlow', 'answer_snapshot.title');
  const status = snapshot.complete
    ? i18nText('agentFlow', 'answer_snapshot.completed')
    : i18nText('agentFlow', 'answer_snapshot.waiting');
  const [expanded, setExpanded] = useState(false);

  const [actionsTarget, setActionsTarget] = useState<HTMLDivElement | null>(null);

  return (
    <section
      aria-label={title}
      className="agent-flow-editor__debug-answer-snapshot"
    >
      <div className="agent-flow-editor__debug-answer-snapshot-header">
        <button
          aria-expanded={expanded}
          className="agent-flow-editor__debug-answer-snapshot-trigger"
          onClick={() => setExpanded((current) => !current)}
          type="button"
        >
          <span className="agent-flow-editor__debug-answer-snapshot-title">
            <FileTextOutlined className="agent-flow-editor__debug-answer-snapshot-icon" />
            <Typography.Text strong>{title}</Typography.Text>
            <Tag color={snapshot.complete ? 'success' : 'warning'}>
              {status}
            </Tag>
          </span>
          <RightOutlined className="agent-flow-editor__debug-workflow-collapse" />
        </button>
        <div ref={setActionsTarget} />
      </div>
      {expanded ? (
        <div className="agent-flow-editor__debug-answer-snapshot-body">
          <RuntimeDebugPayloadBlock
            headerActionsTarget={actionsTarget}
            height="11rem"
            payload={snapshotPayload(snapshot)}
            title={title}
            onLoadArtifact={onLoadArtifact}
            onLoadArtifacts={onLoadArtifacts}
          />
        </div>
      ) : null}
    </section>
  );
}
