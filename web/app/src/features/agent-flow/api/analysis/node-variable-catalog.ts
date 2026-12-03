import { analyzeConsoleApplicationDocument } from '@1flowbase/api-client';
import type { FlowAuthoringDocument } from '@1flowbase/flow-schema';

import { getApplicationsApiBaseUrl } from '../../../applications/api/applications';

type Graph = FlowAuthoringDocument['graph'];

export function analyzeNodeVariables(
  applicationId: string,
  document: FlowAuthoringDocument,
  nodeId: string,
  signal: AbortSignal
) {
  return analyzeConsoleApplicationDocument(
    applicationId,
    { document, node_id: nodeId },
    getApplicationsApiBaseUrl(),
    signal
  );
}

// This is only an invalidation key. The server still decides what is visible.
export function nodeVariableTopology(graph: Graph) {
  const nodes = new Map(graph.nodes.map((node) => [node.id, node]));
  const incoming = new Map<string, Graph['edges']>();
  const children = new Map<string, string[]>();
  for (const edge of graph.edges) {
    const edges = incoming.get(edge.target);
    if (edges) edges.push(edge);
    else incoming.set(edge.target, [edge]);
  }
  for (const node of graph.nodes) {
    if (!node.containerId) continue;
    const ids = children.get(node.containerId);
    if (ids) ids.push(node.id);
    else children.set(node.containerId, [node.id]);
  }

  return (nodeId: string) => {
    if (!nodes.has(nodeId)) return null;
    const directChildren = children.get(nodeId) ?? [];
    const visited = new Set<string>();
    const stack = [nodeId, ...directChildren];
    const parts: string[] = [];
    while (stack.length) {
      const id = stack.pop()!;
      const node = nodes.get(id);
      if (!node || visited.has(id)) continue;
      visited.add(id);
      parts.push(JSON.stringify([node.id, node.type, node.containerId]));
      if (node.containerId) stack.push(node.containerId);
      for (const edge of incoming.get(id) ?? []) {
        parts.push(
          JSON.stringify([
            edge.source,
            edge.target,
            edge.sourceHandle,
            edge.targetHandle,
            edge.containerId
          ])
        );
        stack.push(edge.source);
      }
    }
    return JSON.stringify(parts.sort());
  };
}
