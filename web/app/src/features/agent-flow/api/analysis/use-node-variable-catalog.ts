import type { FlowDocumentAnalysis } from '@1flowbase/api-client';
import type { FlowAuthoringDocument } from '@1flowbase/flow-schema';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import type { DocumentAnalysisState } from './context';
import {
  analyzeNodeVariables,
  nodeVariableTopology
} from './node-variable-catalog';

const REFRESH_DELAY_MS = 300;

type Request = { applicationId: string; nodeId: string; key: string };
type Result = Request & { analysis: FlowDocumentAnalysis | null };

export function useNodeVariableCatalog(
  applicationId: string,
  workingDocument: FlowAuthoringDocument,
  lastSavedDocument: FlowAuthoringDocument,
  selectedNodeId: string | null,
  savedAnalysis: FlowDocumentAnalysis
): DocumentAnalysisState {
  const topology = useMemo(
    () => nodeVariableTopology(workingDocument.graph),
    [workingDocument.graph]
  );
  const savedTopology = useMemo(
    () => nodeVariableTopology(lastSavedDocument.graph),
    [lastSavedDocument.graph]
  );
  const previous = useRef({ applicationId, topology });
  const latestDocument = useRef(workingDocument);
  const [request, setRequest] = useState<Request | null>(null);
  const [results, setResults] = useState(new Map<string, Result>());

  useLayoutEffect(() => {
    const prior = previous.current;
    previous.current = { applicationId, topology };
    latestDocument.current = workingDocument;

    if (prior.applicationId !== applicationId) {
      setRequest(null);
      setResults(new Map());
      return;
    }

    const next = selectedNodeId ? topology(selectedNodeId) : null;
    const before = selectedNodeId ? prior.topology(selectedNodeId) : null;
    if (
      selectedNodeId &&
      next &&
      next !== before &&
      next !== savedTopology(selectedNodeId)
    ) {
      setRequest({ applicationId, nodeId: selectedNodeId, key: next });
    } else if (
      request &&
      (topology(request.nodeId) !== request.key ||
        savedTopology(request.nodeId) === request.key)
    ) {
      setRequest(null);
    }

    // Don't reuse an obsolete response if a node later returns to an old topology.
    if (prior.topology !== topology || request === null) {
      setResults((current) => {
        const invalid = [...current].filter(
          ([id, result]) =>
            topology(id) !== result.key ||
            savedTopology(id) === result.key
        );
        if (!invalid.length) return current;
        const remaining = new Map(current);
        for (const [id] of invalid) remaining.delete(id);
        return remaining;
      });
    }
  }, [
    applicationId,
    request,
    savedTopology,
    selectedNodeId,
    topology,
    workingDocument
  ]);

  useEffect(() => {
    if (!request) return;
    const controller = new AbortController();
    function finish(analysis: FlowDocumentAnalysis | null) {
      if (!request || controller.signal.aborted) return;
      setResults((current) =>
        new Map(current).set(request.nodeId, { ...request, analysis })
      );
      setRequest((current) => (current === request ? null : current));
    }
    const timer = window.setTimeout(() => {
      void analyzeNodeVariables(
        request.applicationId,
        latestDocument.current,
        request.nodeId,
        controller.signal
      ).then(finish, () => finish(null));
    }, REFRESH_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [request]);

  const current = selectedNodeId ? topology(selectedNodeId) : null;
  if (
    !selectedNodeId ||
    !current ||
    current === savedTopology(selectedNodeId)
  ) {
    return { status: 'ready', analysis: savedAnalysis };
  }
  if (
    request?.applicationId === applicationId &&
    request.nodeId === selectedNodeId &&
    request.key === current
  ) {
    return { status: 'pending', analysis: null, isRefreshing: true };
  }
  const result = results.get(selectedNodeId);
  if (result?.applicationId === applicationId && result.key === current) {
    return {
      status: result.analysis ? 'ready' : 'error',
      analysis: result.analysis
    };
  }
  return { status: 'unconfirmed', analysis: null };
}
