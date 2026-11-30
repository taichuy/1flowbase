import { createContext, useContext } from 'react';
import type { FlowDocumentAnalysis } from '@1flowbase/api-client';

export interface DocumentAnalysisState {
  analysis: FlowDocumentAnalysis | null;
  status: 'pending' | 'ready' | 'error' | 'unconfirmed';
  isRefreshing?: boolean;
}

const initialAnalysis: DocumentAnalysisState = {
  analysis: null,
  status: 'pending'
};

export const DocumentAnalysisContext =
  createContext<DocumentAnalysisState | null>(null);
export const useCurrentDocumentAnalysis = () =>
  useContext(DocumentAnalysisContext) ?? initialAnalysis;
