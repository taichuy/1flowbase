import FileTextOutlined from '@ant-design/icons/es/icons/FileTextOutlined';
import RightOutlined from '@ant-design/icons/es/icons/RightOutlined';
import { Tag, Typography } from 'antd';
import { useState } from 'react';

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

function snapshotStatus(snapshot: AgentFlowAnswerSnapshot) {
  return snapshot.complete ? '已完成' : '等待中';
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
  const [expanded, setExpanded] = useState(false);

  const [actionsTarget, setActionsTarget] = useState<HTMLDivElement | null>(null);

  return (
    <section
      aria-label="answer快照"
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
            <Typography.Text strong>answer快照</Typography.Text>
            <Tag color={snapshot.complete ? 'success' : 'warning'}>
              {snapshotStatus(snapshot)}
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
            title="answer快照"
            onLoadArtifact={onLoadArtifact}
            onLoadArtifacts={onLoadArtifacts}
          />
        </div>
      ) : null}
    </section>
  );
}
