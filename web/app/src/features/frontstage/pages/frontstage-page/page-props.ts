import type { FrontstagePageContent } from '../../api/page-content';
import type {
  ConsoleFrontstageBlockNode,
  ConsoleFrontstageBlockRuntimeAssembly
} from '@1flowbase/api-client';
import type { FrontstagePageTab } from '../../api/page-tabs';
import type { FrontStageTreeNode } from '../../lib/page-tree';
import type {
  CreatePageTreeNodeInput,
  MovePageTreeNodeInput,
  PageTreeMutationResult,
  RenamePageTreeNodeInput,
  UpdatePageTreeNodeMetadataInput
} from './page-tree-operations';

export type FrontStagePageProps = {
  workspaceId: string;
  /** Mounted inactive sessions retain DOM and state while runtime preparation pauses. */
  runtimeActive?: boolean;
  pageId?: string;
  tabId?: string;
  blockRuntimeAssembly?: ConsoleFrontstageBlockRuntimeAssembly;
  blockRuntimeInputs?: Record<string, unknown>;
  blockRoots?: ConsoleFrontstageBlockNode[];
  isBlockRootsLoading?: boolean;
  hasBlockRootsLoadError?: boolean;
  isBlockRuntimeRoute?: boolean;
  isBlockRuntimeLoading?: boolean;
  hasBlockRuntimeLoadError?: boolean;
  isBlockRuntimePermissionDenied?: boolean;
  onRetryLoadBlockRuntime?: () => void;
  onNavigateBlock?: (
    blockId: string | null,
    options?: {
      replace?: boolean;
      inputs?: Readonly<Record<string, string>>;
    }
  ) => void;
  showSidebar?: boolean;
  autoSelectFirstPage?: boolean;
  onNavigatePage?: (pageId?: string) => void;
  onNavigateTab?: (tab: FrontstagePageTab) => void;
  initialPageTree?: FrontStageTreeNode[];
  /** Full backend navigation tree for choosing destinations outside the sidebar scope. */
  navigationPageTree?: FrontStageTreeNode[];
  pageTreeRootId?: string | null;
  isPageTreeLoading?: boolean;
  hasPageTreeLoadError?: boolean;
  onRetryLoadPageTree?: () => void;
  pageContent?: FrontstagePageContent;
  isPageContentLoading?: boolean;
  hasPageContentLoadError?: boolean;
  isPageContentPermissionDenied?: boolean;
  onRetryLoadPageContent?: () => void;
  onRefreshPage?: () => Promise<void | 'conditional'>;
  isPageTreeMutating?: boolean;
  pageTreeMutationError?: Error | null;
  onCreateGroupNode?: (
    input: CreatePageTreeNodeInput
  ) => Promise<PageTreeMutationResult | void>;
  onCreatePageNode?: (
    input: CreatePageTreeNodeInput
  ) => Promise<PageTreeMutationResult | void>;
  onRenamePageNode?: (
    nodeId: string,
    input: RenamePageTreeNodeInput
  ) => Promise<PageTreeMutationResult | void>;
  onUpdatePageNodeMetadata?: (
    nodeId: string,
    input: UpdatePageTreeNodeMetadataInput
  ) => Promise<PageTreeMutationResult | void>;
  onMovePageNode?: (
    nodeId: string,
    input: MovePageTreeNodeInput
  ) => Promise<PageTreeMutationResult | void>;
  onDeletePageNode?: (nodeId: string) => Promise<void>;
};
