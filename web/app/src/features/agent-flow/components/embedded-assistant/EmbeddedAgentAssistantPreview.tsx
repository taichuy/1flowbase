import { withUserPreferenceWriteAccess } from '../../../../shared/user-preferences/user-preferences';
import { AssistantConversationSubtitle } from './AssistantConversationSubtitle';
import {
  assistantConversationKey,
  assistantConversationGroup,
  upsertAssistantConversation,
  assistantRunStatusIndicator
} from './assistant-conversation-presentation';

import {
  listConsoleAssistantConversations,
  subscribeConsoleAssistantConversationsWebSocket,
  updateConsoleAssistantSettings,
  type ConsoleAssistantConversationPage,
  type ConsoleAssistantPreference
} from '@1flowbase/api-client';

import CloseOutlined from '@ant-design/icons/es/icons/CloseOutlined';

import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import WarningOutlined from '@ant-design/icons/es/icons/WarningOutlined';
import Conversations from '@ant-design/x/es/conversations';
import { Alert, Button, Checkbox, Form } from 'antd';
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent
} from 'react';
import { createPortal } from 'react-dom';

import { AssistantSettingsModal } from '../assistant-plugin/AssistantSettingsModal';
import { useEmbeddedAssistantSession } from '../../hooks/useEmbeddedAssistantSession';
import { useEmbeddedAssistantSettings } from '../../hooks/useEmbeddedAssistantSettings';
import {
  fetchRuntimeDebugArtifact,
  fetchRuntimeDebugArtifacts,
  type AgentFlowDebugMessage
} from '../../api/runtime';
import { i18nText } from '../../../../shared/i18n/text';
import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';

import { useAuthStore } from '../../../../state/auth-store';
import {
  ensureConsoleOperationAccess,
  useConsoleOperationAccess
} from '../../../../state/console-operation-access';
import {
  WindowWorkspaceWindow,
  type WindowWorkspaceResizeEdge
} from '../../../../shared/ui/window-workspace/WindowWorkspaceWindow';
import { getWindowWorkspaceViewport } from '../../../../shared/ui/window-workspace/window-workspace-geometry';
import { useWindowWorkspace } from '../../../../shared/ui/window-workspace/window-workspace-context';
import type { WindowWorkspaceEntry, WindowWorkspaceRect } from '../../../../shared/ui/window-workspace/window-workspace-state';
import { PageReferenceDraftRow } from '../debug-console/conversation/PageReferenceTag';
import { useAssistantPageReferenceSelection } from './useAssistantPageReferenceSelection';
import { writeAssistantWindowSize } from './assistant-window-size-storage';
import { ASSISTANT_WINDOW_ID } from './assistant-window-geometry';
import '../editor/styles/shell.css';
import './embedded-assistant.css';

const AssistantPanelPlugin = lazy(() =>
  import('../assistant-plugin/AssistantPanelPlugin').then((module) => ({
    default: module.AssistantPanelPlugin
  }))
);
const AssistantRunNodePanel = lazy(() =>
  import('./AssistantRunActivityPanel').then((module) => ({
    default: module.AssistantRunNodePanel
  }))
);
const AssistantRunTimeline = lazy(() =>
  import('./AssistantRunActivityPanel').then((module) => ({
    default: module.AssistantRunTimeline
  }))
);

function hasChangedPreference(
  current: ConsoleAssistantPreference | undefined,
  next: ConsoleAssistantPreference
) {
  if (!current || current.application_id !== next.application_id) {
    return true;
  }
  return (
    current.mcp_instance_ids.join('\u0000') !==
      next.mcp_instance_ids.join('\u0000') ||
    current.enabled_client_tools.join('\u0000') !==
      next.enabled_client_tools.join('\u0000')
  );
}

const ASSISTANT_HISTORY_DEFAULT_WIDTH = 280;
const ASSISTANT_HISTORY_MIN_WIDTH = 180;
const ASSISTANT_CONVERSATION_MIN_WIDTH = 220;
const ASSISTANT_HISTORY_RESIZE_WIDTH = 12;

type AssistantHistoryExpansionSide = 'left' | 'right';

type AssistantHistoryVisit = {
  owner: { applicationId: string; workspaceId: string | undefined };
  csrfToken: string;
};

type PreviewProps = {
  open: boolean;
  inline?: boolean;
  pageKey: string;
  onClose: () => void;
  clientTools?: import('@1flowbase/api-client').ConsoleAssistantClientTools;
};

export function EmbeddedAgentAssistantPreview(props: PreviewProps) {
  return props.inline ? (
    <AssistantPreviewContent {...props} mobile />
  ) : (
    <FloatingAssistantPreview {...props} />
  );
}

function FloatingAssistantPreview(props: PreviewProps) {
  const workspace = useWindowWorkspace();
  const { toggleMaximized } = workspace;
  const windowEntry = workspace.state.windows.find(
    (entry) => entry.id === ASSISTANT_WINDOW_ID
  );
  const [mobile, setMobile] = useState(false);
  const maximized = windowEntry?.maximized;
  const maximizePending = useRef(false);

  useEffect(() => {
    if (maximized !== false) maximizePending.current = false;
    const syncViewport = () => {
      const narrow = window.innerWidth <= 640;
      setMobile(narrow);
      if (narrow && maximized === false && !maximizePending.current) {
        // A second toggle before the workspace commits would undo the first.
        maximizePending.current = true;
        toggleMaximized(ASSISTANT_WINDOW_ID, getWindowWorkspaceViewport());
      }
    };
    syncViewport();
    window.addEventListener('resize', syncViewport);
    return () => window.removeEventListener('resize', syncViewport);
  }, [toggleMaximized, maximized]);

  return (
    <AssistantPreviewContent
      {...props}
      mobile={mobile}
      workspace={workspace}
      windowEntry={windowEntry}
    />
  );
}

function AssistantPreviewContent({
  open,
  pageKey,
  onClose,
  clientTools,
  mobile,
  workspace,
  windowEntry
}: PreviewProps & {
  mobile: boolean;
  workspace?: ReturnType<typeof useWindowWorkspace>;
  windowEntry?: WindowWorkspaceEntry;
}) {
  const inline = !workspace;
  const canAccess = useConsoleOperationAccess();
  const canUpdateSettings = canAccess('assistant_update_settings');
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const workspaceId = useAuthStore(
    (state) => state.actor?.current_workspace_id
  );
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [activityMessageId, setActivityMessageId] = useState<string | null>(
    null
  );
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyPage, setHistoryPage] =
    useState<ConsoleAssistantConversationPage | null>(null);
  const [saving, setSaving] = useState(false);
  const {
    settings,
    setSettings,
    invalidateSettingsRead,
    refreshError,
    refreshSettings,
    refreshing
  } = useEmbeddedAssistantSettings({ open, workspaceId, saving, csrfToken });
  const [historyWidth, setHistoryWidth] = useState(
    ASSISTANT_HISTORY_DEFAULT_WIDTH
  );
  const [isResizingHistory, setIsResizingHistory] = useState(false);
  const [historyFullView, setHistoryFullView] = useState(false);
  const historyResizeCleanupRef = useRef<(() => void) | null>(null);
  const historyExpansionSideRef = useRef<AssistantHistoryExpansionSide | null>(
    null
  );
  const historyExpansionWidthRef = useRef(0);
  const historyLeftResizeWidthRef = useRef(0);
  const historyLayoutRef = useRef<HTMLDivElement | null>(null);
  const historyWidthRef = useRef(historyWidth);
  const assistantWindowRectRef = useRef<WindowWorkspaceRect | null>(null);
  const assistantOpenRef = useRef(open);
  const [form] = Form.useForm<ConsoleAssistantPreference>();
  const session = useEmbeddedAssistantSession(
    settings?.preference.application_id ?? null,
    clientTools
  );
  const {
    resumeActiveRun,
    disconnectSession,
    canChangeConversation,
    startNewConversation
  } = session;
  const newConversation = useMemo(
    () => inline
      ? {
          disabled: !canChangeConversation,
          onClick: () => { void startNewConversation(); }
        }
      : undefined,
    [inline, canChangeConversation, startNewConversation]
  );
  const activityMessage =
    session.messages.find(
      (message) =>
        message.id === activityMessageId && message.role === 'assistant'
    ) ?? null;
  const latestRunMessage =
    [...session.messages]
      .reverse()
      .find((message) => message.role === 'assistant' && message.runId) ?? null;
  const sidePanelOpen = historyOpen || activityMessage !== null;

  useEffect(() => {
    const wasOpen = assistantOpenRef.current;
    assistantOpenRef.current = open;
    if (wasOpen === open) {
      return;
    }
    if (open) {
      resumeActiveRun();
    } else {
      disconnectSession();
    }
  }, [open, disconnectSession, resumeActiveRun]);

  useEffect(() => {
    if (open) {
      return;
    }
    setSettingsOpen(false);
    setHistoryOpen(false);
    setActivityMessageId(null);
    setHistoryFullView(false);
    historyExpansionSideRef.current = null;
    historyExpansionWidthRef.current = 0;
    historyLeftResizeWidthRef.current = 0;
  }, [open]);
  const pageReferenceSelection = useAssistantPageReferenceSelection({
    active: open,
    duplicateMessage: i18nText(
      'appShell',
      'auto.assistant_page_reference_duplicate'
    ),
    maxBytes: settings?.page_reference_max_bytes ?? 0,
    maxCount: settings?.page_reference_max_count ?? 0,
    maxTotalBytes: settings?.page_reference_max_total_bytes ?? 0,
    pageKey: `${workspaceId ?? ''}:${pageKey}`,
    selectionHint: i18nText(
      'appShell',
      'auto.assistant_page_reference_selection_hint'
    ),
    tooManyMessage: useCallback(
      (maxCount: number) =>
        i18nText('appShell', 'auto.assistant_page_reference_too_many', {
          value1: maxCount
        }),
      []
    ),
    tooLargeMessage: useCallback(
      (actualBytes: number, maxBytes: number) =>
        i18nText('appShell', 'auto.assistant_page_reference_too_large', {
          value1: actualBytes,
          value2: maxBytes
        }),
      []
    ),
    totalTooLargeMessage: useCallback(
      (actualBytes: number, maxBytes: number) =>
        i18nText('appShell', 'auto.assistant_page_reference_total_too_large', {
          value1: actualBytes,
          value2: maxBytes
        }),
      []
    ),
    unsupportedIsolatedFrameMessage: i18nText(
      'appShell',
      'auto.assistant_page_reference_isolated_frame_unsupported'
    )
  });

  useEffect(() => {
    setSettingsOpen(false);
    setHistoryOpen(false);
    setActivityMessageId(null);
    setHistoryFullView(false);
    historyExpansionSideRef.current = null;
    historyExpansionWidthRef.current = 0;
    historyLeftResizeWidthRef.current = 0;
  }, [workspaceId]);

  const selectedFlow = settings?.published_agent_flows.find(
    (flow) => flow.application_id === settings.preference.application_id
  );
  const applicationId = settings?.preference.application_id ?? null;
  const historyOwner = useMemo(
    () => applicationId ? { applicationId, workspaceId } : null,
    [applicationId, workspaceId]
  );
  const historyActive = open && historyOpen;
  const historyVisitRef = useRef<AssistantHistoryVisit | null>(null);
  useLayoutEffect(() => {
    const visit = historyActive && historyOwner && csrfToken
      ? { owner: historyOwner, csrfToken }
      : null;
    // Retire the visit at commit, before passive socket cleanup can run.
    historyVisitRef.current = visit;
    setHistoryPage(null);
    setHistoryLoading(visit !== null);
    return () => {
      if (historyVisitRef.current === visit) historyVisitRef.current = null;
    };
  }, [csrfToken, historyActive, historyOwner]);
  const ownsHistoryVisit = useCallback((visit: AssistantHistoryVisit) => {
    if (historyVisitRef.current !== visit) return false;
    const auth = useAuthStore.getState();
    return auth.actor?.current_workspace_id === visit.owner.workspaceId &&
      auth.csrfToken === visit.csrfToken;
  }, []);
  const renderAssistantMessageMain = useCallback(
    (message: AgentFlowDebugMessage) =>
      applicationId && message.presentation === 'answer' ? (
        <Suspense fallback={null}>
          <AssistantRunTimeline
            applicationId={applicationId}
            message={message}
          />
        </Suspense>
      ) : undefined,
    [applicationId]
  );

  const loadHistory = useCallback(
    async (visit: AssistantHistoryVisit, page: number) => {
      if (!ownsHistoryVisit(visit)) return;
      setHistoryLoading(true);
      try {
        const next = await listConsoleAssistantConversations(visit.owner.applicationId, {
          page,
          pageSize: 20
        });
        // The visit can retire while the request is in flight.
        if (ownsHistoryVisit(visit)) {
          setHistoryPage((current) =>
            page === 1
              ? next
              : { ...next, items: [...(current?.items ?? []), ...next.items] }
          );
        }
      } catch {
        // Keep the current page on failure so load-more can be retried.
        // A retired failure has no visible effect.
      } finally {
        if (ownsHistoryVisit(visit)) setHistoryLoading(false);
      }
    },
    [ownsHistoryVisit]
  );

  useEffect(() => {
    const visit = historyVisitRef.current;
    if (!visit || !ownsHistoryVisit(visit)) return;
    let controller: AbortController | undefined;
    void subscribeConsoleAssistantConversationsWebSocket(
      visit.owner.applicationId,
      visit.csrfToken,
      {
        getAbortController: (nextController) => {
          if (!ownsHistoryVisit(visit)) {
            nextController.abort();
            return;
          }
          controller = nextController;
        },
        onSnapshot: (page) => {
          if (ownsHistoryVisit(visit)) {
            setHistoryPage(page);
            setHistoryLoading(false);
          }
        },
        onConversation: (item, eventType) => {
          if (ownsHistoryVisit(visit)) {
            setHistoryPage((current) =>
              current
                ? upsertAssistantConversation(current, item, eventType)
                : current
            );
          }
        }
      }
    ).catch(() => loadHistory(visit, 1));
    return () => controller?.abort();
  }, [csrfToken, historyActive, historyOwner, loadHistory, ownsHistoryVisit]);
  assistantWindowRectRef.current = windowEntry?.rect ?? null;
  historyWidthRef.current = historyWidth;
  const assistantWindowZIndex = 1050 + (windowEntry?.z_index ?? 0);
  const assistantSettingsModalZIndex = 1100 + (windowEntry?.z_index ?? 0);

  function assistantHistoryOccupiedWidth() {
    return historyWidthRef.current + ASSISTANT_HISTORY_RESIZE_WIDTH;
  }

  function assistantHistoryMaxWidth() {
    const rect = assistantWindowRectRef.current;
    if (!rect) {
      return historyWidthRef.current;
    }
    return Math.max(
      ASSISTANT_HISTORY_MIN_WIDTH,
      rect.width -
        ASSISTANT_HISTORY_RESIZE_WIDTH -
        ASSISTANT_CONVERSATION_MIN_WIDTH
    );
  }

  function expandSidePanel() {
    const rect = assistantWindowRectRef.current;
    if (!rect || mobile) {
      historyExpansionSideRef.current = null;
      historyExpansionWidthRef.current = 0;
      historyLeftResizeWidthRef.current = 0;
      setHistoryFullView(true);
      return;
    }
    const viewport = getWindowWorkspaceViewport();
    const occupiedWidth = assistantHistoryOccupiedWidth();
    const leftSpace = rect.left - (viewport.left + 8);
    const rightSpace =
      viewport.left + viewport.width - 8 - (rect.left + rect.width);
    const side: AssistantHistoryExpansionSide | null =
      leftSpace >= occupiedWidth
        ? 'left'
        : rightSpace >= occupiedWidth
          ? 'right'
          : null;

    if (!side) {
      historyExpansionSideRef.current = null;
      historyExpansionWidthRef.current = 0;
      historyLeftResizeWidthRef.current = 0;
      setHistoryFullView(true);
      return;
    }

    const nextRect =
      side === 'left'
        ? {
            ...rect,
            left: rect.left - occupiedWidth,
            width: rect.width + occupiedWidth
          }
        : { ...rect, width: rect.width + occupiedWidth };
    historyExpansionSideRef.current = side;
    historyExpansionWidthRef.current = occupiedWidth;
    historyLeftResizeWidthRef.current = 0;
    assistantWindowRectRef.current = nextRect;
    workspace?.setRect(ASSISTANT_WINDOW_ID, nextRect);
    setHistoryFullView(false);
  }

  function openHistory() {
    if (!sidePanelOpen) {
      expandSidePanel();
    }
    setActivityMessageId(null);
    setHistoryOpen(true);
  }

  function toggleHistory() {
    if (historyOpen) {
      closeHistory();
      return;
    }
    openHistory();
  }

  function collapseSidePanel() {
    const side = historyExpansionSideRef.current;
    const rect = assistantWindowRectRef.current;
    if (side && rect) {
      const expansionWidth = historyExpansionWidthRef.current;
      const leftResizeWidth = historyLeftResizeWidthRef.current;
      const nextWidth = Math.max(
        400,
        rect.width - expansionWidth - leftResizeWidth
      );
      const nextRect =
        side === 'left'
          ? {
              ...rect,
              left: rect.left + expansionWidth + leftResizeWidth,
              width: nextWidth
            }
          : { ...rect, left: rect.left + leftResizeWidth, width: nextWidth };
      assistantWindowRectRef.current = nextRect;
      workspace?.setRect(ASSISTANT_WINDOW_ID, nextRect);
    }
    historyExpansionSideRef.current = null;
    historyExpansionWidthRef.current = 0;
    historyLeftResizeWidthRef.current = 0;
    setHistoryFullView(false);
  }

  function closeHistory() {
    collapseSidePanel();
    setHistoryOpen(false);
  }

  function openActivity(messageId: string) {
    if (!sidePanelOpen) {
      expandSidePanel();
    }
    setHistoryOpen(false);
    setActivityMessageId(messageId);
  }

  function closeActivity() {
    collapseSidePanel();
    setActivityMessageId(null);
  }

  useEffect(() => {
    if (!open || !sidePanelOpen) {
      return;
    }
    const rect = assistantWindowRectRef.current;
    const chatWidth = rect ? rect.width - assistantHistoryOccupiedWidth() : 0;
    if (
      !mobile &&
      !historyFullView &&
      chatWidth >= ASSISTANT_CONVERSATION_MIN_WIDTH
    ) {
      return;
    }
    historyExpansionSideRef.current = null;
    historyExpansionWidthRef.current = 0;
    historyLeftResizeWidthRef.current = 0;
    setHistoryFullView(true);
  }, [historyFullView, mobile, open, sidePanelOpen, windowEntry?.rect.width]);

  useEffect(() => () => historyResizeCleanupRef.current?.(), []);

  function startHistoryResize(event: ReactMouseEvent<HTMLDivElement>) {
    if (mobile) {
      return;
    }
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = historyWidth;
    const maxWidth = assistantHistoryMaxWidth();
    const previousCursor = document.body.style.cursor;
    const previousUserSelect = document.body.style.userSelect;

    historyResizeCleanupRef.current?.();
    setIsResizingHistory(true);
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';

    const onMouseMove = (moveEvent: MouseEvent) => {
      const nextWidth = Math.min(
        Math.max(
          ASSISTANT_HISTORY_MIN_WIDTH,
          startWidth + moveEvent.clientX - startX
        ),
        maxWidth
      );
      const currentWidth = historyWidthRef.current;
      if (nextWidth === currentWidth) {
        return;
      }
      historyWidthRef.current = nextWidth;
      setHistoryWidth(nextWidth);
    };
    const cleanup = () => {
      window.removeEventListener('mousemove', onMouseMove);
      window.removeEventListener('mouseup', cleanup);
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousUserSelect;
      historyResizeCleanupRef.current = null;
      setIsResizingHistory(false);
      persistAssistantWindowSize(assistantWindowRectRef.current);
    };

    historyResizeCleanupRef.current = cleanup;
    window.addEventListener('mousemove', onMouseMove);
    window.addEventListener('mouseup', cleanup);
  }

  function updateAssistantWindowRect(
    nextRect: WindowWorkspaceRect,
    resizeEdge?: WindowWorkspaceResizeEdge
  ) {
    const currentRect = assistantWindowRectRef.current;
    if (
      currentRect &&
      resizeEdge === 'left' &&
      sidePanelOpen &&
      !mobile &&
      !historyFullView
    ) {
      const requestedDelta = nextRect.width - currentRect.width;
      const nextHistoryWidth = Math.max(
        ASSISTANT_HISTORY_MIN_WIDTH,
        historyWidthRef.current + requestedDelta
      );
      const acceptedDelta = nextHistoryWidth - historyWidthRef.current;
      const acceptedRect = {
        ...nextRect,
        left: currentRect.left - acceptedDelta,
        width: currentRect.width + acceptedDelta
      };
      historyWidthRef.current = nextHistoryWidth;
      historyLeftResizeWidthRef.current += acceptedDelta;
      assistantWindowRectRef.current = acceptedRect;
      setHistoryWidth(nextHistoryWidth);
      workspace?.setRect(ASSISTANT_WINDOW_ID, acceptedRect);
      return;
    }
    assistantWindowRectRef.current = nextRect;
    workspace?.setRect(ASSISTANT_WINDOW_ID, nextRect);
  }

  function persistAssistantWindowSize(rect: WindowWorkspaceRect | null) {
    if (!rect) return;
    const historyOccupiedWidth =
      sidePanelOpen && !mobile && !historyFullView
        ? historyWidthRef.current + ASSISTANT_HISTORY_RESIZE_WIDTH
        : 0;
    withUserPreferenceWriteAccess(() => writeAssistantWindowSize({
      conversationWidth: rect.width - historyOccupiedWidth,
      windowHeight: rect.height
    }));
  }

  async function saveSettings() {
    if (!canUpdateSettings || !csrfToken || refreshing) {
      return;
    }
    return saveValidatedSettings(await form.validateFields(), csrfToken);
  }

  async function saveValidatedSettings(preference: ConsoleAssistantPreference, token: string) {
    const access = await ensureConsoleOperationAccess(['assistant_update_settings']);
    if (!access.assistant_update_settings || useAuthStore.getState().csrfToken !== token) return;
    invalidateSettingsRead();
    setSaving(true);
    try {
      const nextSettings = await updateConsoleAssistantSettings(
        preference,
        token
      );
      const changed = hasChangedPreference(settings?.preference, preference);
      setSettings(nextSettings);
      if (changed) {
        session.clearSession();
      }
      setSettingsOpen(false);
    } finally {
      setSaving(false);
    }
  }

  async function updateRuntimePreference(
    patch: Pick<ConsoleAssistantPreference, 'model' | 'reasoning_effort'>
  ) {
    if (!canUpdateSettings || !csrfToken || !settings || refreshing) {
      return;
    }
    invalidateSettingsRead();
    setSaving(true);
    try {
      setSettings(
        await updateConsoleAssistantSettings(
          { ...settings.preference, ...patch },
          csrfToken
        )
      );
    } finally {
      setSaving(false);
    }
  }

  if (typeof document === 'undefined') {
    return null;
  }

  const panel = inline || (open && windowEntry) ? (
          <div
            className="embedded-agent-assistant-preview__layout"
            data-history-full={historyFullView}
            data-history-open={sidePanelOpen}
            ref={historyLayoutRef}
          >
            {sidePanelOpen ? (
              <aside
                aria-label={
                  activityMessage
                    ? i18nText('appShell', 'auto.assistant_activity')
                    : i18nText('appShell', 'auto.assistant_history')
                }
                className="embedded-agent-assistant-preview__history"
                data-resizing={isResizingHistory ? 'true' : 'false'}
                data-testid="embedded-agent-assistant-history"
                style={
                  mobile || historyFullView
                    ? undefined
                    : { width: `${historyWidth}px` }
                }
              >
                <div className="embedded-agent-assistant-preview__history-content">
                  <div className="embedded-agent-assistant-preview__history-header">
                    <span className="embedded-agent-assistant-preview__history-title">
                      {activityMessage
                        ? i18nText('appShell', 'auto.assistant_activity')
                        : i18nText('appShell', 'auto.assistant_history')}
                    </span>
                    <Button
                      aria-label={i18nText('agentFlow', 'auto.close', {
                        value1: activityMessage
                          ? i18nText('appShell', 'auto.assistant_activity')
                          : i18nText('appShell', 'auto.assistant_history')
                      })}
                      icon={<CloseOutlined />}
                      size="small"
                      type="text"
                      onClick={activityMessage ? closeActivity : closeHistory}
                    />
                  </div>
                  <div className="embedded-agent-assistant-preview__history-body">
                    {activityMessage && applicationId ? (
                      <Suspense fallback={null}>
                        <AssistantRunNodePanel
                          applicationId={applicationId}
                          message={activityMessage}
                        />
                      </Suspense>
                    ) : (
                      <>
                        <Conversations
                          activeKey={
                            session.conversationId
                              ? `conversation:${session.conversationId}`
                              : session.legacyFlowRunId
                                ? `legacy:${session.legacyFlowRunId}`
                                : undefined
                          }
                          creation={{
                            align: 'start',
                            disabled: !session.canChangeConversation,
                            icon: <PlusOutlined />,
                            label: i18nText(
                              'appShell',
                              'auto.assistant_new_conversation'
                            ),
                            onClick: () => {
                              void session
                                .startNewConversation()
                                .then((created) => {
                                  if (created) {
                                    closeHistory();
                                  }
                                });
                            }
                          }}
                          groupable
                          items={historyPage?.items.map((item) => ({
                            disabled:
                              historyLoading || session.restoringHistory,
                            group: assistantConversationGroup(item.updated_at),
                            key: assistantConversationKey(item),
                            label: (
                              <span className="embedded-agent-assistant-preview__history-item">
                                <span className="embedded-agent-assistant-preview__history-item-title">
                                  {item.title ??
                                    (item.conversation_id
                                      ? i18nText(
                                          'appShell',
                                          'auto.assistant_new_conversation'
                                        )
                                      : i18nText(
                                          'appShell',
                                          'auto.assistant_legacy_snapshot'
                                        ))}
                                </span>
                                {assistantRunStatusIndicator(
                                  item.latest_flow_run_status
                                )}
                              </span>
                            )
                          }))}
                          onActiveChange={(key) => {
                            const item = historyPage?.items.find(
                              (candidate) =>
                                assistantConversationKey(candidate) === key
                            );
                            if (!item) {
                              return;
                            }
                            void session
                              .restoreConversation({
                                conversationId: item.conversation_id,
                                legacyFlowRunId: item.legacy_flow_run_id,
                                latestFlowRunId: item.latest_flow_run_id,
                                latestFlowRunStatus: item.latest_flow_run_status
                              })
                              .then((restored) => {
                                if (restored && item.conversation_id) {
                                  closeHistory();
                                }
                              });
                          }}
                        />
                        {session.legacyFlowRunId ? (
                          <Button
                            block
                            disabled={!session.canChangeConversation}
                            onClick={() => {
                              void session
                                .startNewConversation(
                                  session.legacyFlowRunId ?? undefined
                                )
                                .then((created) => {
                                  if (created) {
                                    closeHistory();
                                  }
                                });
                            }}
                          >
                            {i18nText(
                              'appShell',
                              'auto.assistant_continue_legacy_snapshot'
                            )}
                          </Button>
                        ) : null}
                        {historyPage &&
                        historyPage.items.length < historyPage.total ? (
                          <Button
                            block
                            disabled={historyLoading}
                            onClick={() => {
                              const visit = historyVisitRef.current;
                              if (visit) void loadHistory(visit, historyPage.page + 1);
                            }}
                          >
                            {i18nText('appShell', 'auto.assistant_load_more')}
                          </Button>
                        ) : null}
                      </>
                    )}
                  </div>
                </div>
                <div
                  aria-label={`${i18nText(
                    'appShell',
                    'auto.assistant_history'
                  )} width`}
                  aria-orientation="vertical"
                  className="embedded-agent-assistant-preview__history-resize"
                  data-testid="embedded-agent-assistant-history-resize"
                  hidden={mobile || historyFullView}
                  role="separator"
                  aria-valuenow={historyWidth}
                  aria-valuemin={ASSISTANT_HISTORY_MIN_WIDTH}
                  aria-valuemax={assistantHistoryMaxWidth()}
                  tabIndex={0}
                  onKeyDown={(event) => {
                    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight')
                      return;
                    event.preventDefault();
                    const delta = event.key === 'ArrowLeft' ? -10 : 10;
                    const nextWidth = Math.min(
                      Math.max(
                        ASSISTANT_HISTORY_MIN_WIDTH,
                        historyWidthRef.current + delta
                      ),
                      assistantHistoryMaxWidth()
                    );
                    historyWidthRef.current = nextWidth;
                    setHistoryWidth(nextWidth);
                    persistAssistantWindowSize(assistantWindowRectRef.current);
                  }}
                  onMouseDown={startHistoryResize}
                />
              </aside>
            ) : null}
            <div
              className="embedded-agent-assistant-preview__conversation"
              hidden={(mobile || historyFullView) && sidePanelOpen}
            >
              <Suspense
                fallback={
                  <LoadingState compact className="loading-state--panel" />
                }
              >
                <AssistantPanelPlugin
                  assistantMessageMainRender={renderAssistantMessageMain}
                  clearDisabled={!session.canEditCurrentConversation}
                  composerHeader={
                    pageReferenceSelection.references.length > 0 ||
                    pageReferenceSelection.error ||
                    refreshError ? (
                      <div>
                        {refreshError ? (
                          <Alert
                            type="warning"
                            showIcon
                            title={i18nText(
                              'appShell',
                              'auto.assistant_settings_refresh_failed'
                            )}
                          />
                        ) : null}
                        {pageReferenceSelection.references.map(
                          (reference, index) => (
                            <PageReferenceDraftRow
                              key={`${reference.page_url}:${reference.outer_html}`}
                              reference={reference}
                              removeLabel={i18nText(
                                'appShell',
                                'auto.assistant_remove_page_reference'
                              )}
                              onRemove={() =>
                                pageReferenceSelection.removeReference(index)
                              }
                            />
                          )
                        )}
                        {pageReferenceSelection.error ? (
                          <div
                            className="embedded-agent-assistant-preview__page-reference-error"
                            role="alert"
                          >
                            <WarningOutlined />
                            <span>{pageReferenceSelection.error}</span>
                          </div>
                        ) : null}
                      </div>
                    ) : undefined
                  }
                  runtime={
                    settings
                      ? {
                          run_capabilities: settings.run_capabilities,
                          preference: settings.preference,
                          contextSnapshot:
                            session.contextSnapshot ??
                            (session.messages.length === 0
                              ? { input_tokens: 0 }
                              : undefined),
                          onChangePreference: updateRuntimePreference,
                          onRefresh: refreshSettings,
                          refreshing: refreshing || saving,
                          readOnly: !canUpdateSettings
                        }
                      : undefined
                  }
                  selection={{
                    selecting: pageReferenceSelection.selecting,
                    disabled: !settings || !session.canEditCurrentConversation,
                    onToggle: pageReferenceSelection.selecting
                      ? pageReferenceSelection.cancelSelection
                      : pageReferenceSelection.startSelection
                  }}
                  activity={{
                    disabled: !latestRunMessage,
                    onClick: () => {
                      if (latestRunMessage) openActivity(latestRunMessage.id);
                    }
                  }}
                  history={{ disabled: !settings, onClick: toggleHistory }}
                  settingsAction={{
                    disabled: !settings,
                    onClick: () => {
                      if (settings) form.setFieldsValue(settings.preference);
                      setSettingsOpen(true);
                    }
                  }}
                  overlayZIndex={assistantSettingsModalZIndex}
                  messages={session.messages}
                  runContext={session.runContext}
                  status={session.status}
                  stopping={session.stopping}
                  subtitle={
                    selectedFlow?.name || session.conversationId ? (
                      <AssistantConversationSubtitle
                        conversationId={session.conversationId}
                        flowName={selectedFlow?.name}
                      />
                    ) : undefined
                  }
                  title={i18nText('appShell', 'auto.assistant')}
                  onChangeRunContextValue={session.setRunContextValue}
                  onClearSession={session.clearSession}
                  onClose={inline ? undefined : onClose}
                  showClearAction={!inline}
                  emptyDescription={inline ? i18nText('appShell', 'dock.assistant_welcome') : undefined}
                  newConversation={newConversation}
                  onLoadArtifact={
                    applicationId
                      ? (artifactRef) =>
                          fetchRuntimeDebugArtifact(applicationId, artifactRef)
                      : undefined
                  }
                  onLoadArtifacts={
                    applicationId
                      ? (artifactRefs) =>
                          fetchRuntimeDebugArtifacts(
                            applicationId,
                            artifactRefs
                          )
                      : undefined
                  }
                  onOpenMessageLog={(message) => openActivity(message.id)}
                  onStopRun={() => {
                    void session.stopRun();
                  }}
                  onSubmitPrompt={(prompt) => {
                    const pageReferences = pageReferenceSelection.references;
                    pageReferenceSelection.clearReferences();
                    void session.submitPrompt(prompt, pageReferences);
                  }}
                />
              </Suspense>
            </div>
          </div>
  ) : null;
  const content = (
    <>
      {inline ? <section className="embedded-agent-assistant-preview mobile-ai-page">{panel}</section> : open && windowEntry ? (
        <WindowWorkspaceWindow
          active={
            windowEntry.z_index ===
            Math.max(
              ...workspace.state.windows.map((entry) => entry.z_index)
            )
          }
          bodyClassName="embedded-agent-assistant-preview__body"
          className="embedded-agent-assistant-preview"
          dragHandleSelector=".agent-flow-editor__dock-panel-header"
          initialRect={() => windowEntry.rect}
          minHeight={320}
          minWidth={400}
          rect={windowEntry.rect}
          resizeEdges={['left', 'right', 'bottom']}
          resizeLabel={(edge) =>
            `${i18nText('appShell', 'auto.assistant')} ${edge}`
          }
          testId={ASSISTANT_WINDOW_ID}
          title={i18nText('appShell', 'auto.assistant')}
          zIndex={assistantWindowZIndex}
          onActivate={() => workspace.activate(ASSISTANT_WINDOW_ID)}
          onInteractionEnd={persistAssistantWindowSize}
          onRectChange={updateAssistantWindowRect}
        >
          {panel}
        </WindowWorkspaceWindow>
      ) : null}
      <AssistantSettingsModal
        form={form}
        applications={settings?.published_agent_flows ?? []}
        mcpInstances={
          settings?.enabled_mcp_instances.map((instance) => ({
            value: instance.instance_id,
            label: instance.name
          })) ?? []
        }
        onApplicationChange={(applicationId) => {
          if (applicationId !== settings?.preference.application_id) {
            form.setFieldsValue({ model: null, reasoning_effort: null });
          }
        }}
        confirmLoading={saving || refreshing}
        disabled={!canUpdateSettings}
        okButtonProps={{ disabled: !canUpdateSettings }}
        open={open && settingsOpen}
        zIndex={assistantSettingsModalZIndex}
        onCancel={() => setSettingsOpen(false)}
        onOk={() => void saveSettings()}
      >
        <Form.Item
          label={i18nText('appShell', 'auto.assistant_client_tools')}
          name="enabled_client_tools"
        >
          <Checkbox.Group
            options={[
              {
                value: 'get_client_context',
                label: i18nText(
                  'appShell',
                  'auto.assistant_client_context_tool'
                )
              },
              {
                value: 'refresh_client_view',
                label: i18nText(
                  'appShell',
                  'auto.assistant_client_refresh_tool'
                )
              }
            ]}
          />
        </Form.Item>
        <Button
          disabled={!canUpdateSettings || !settings || saving}
          onClick={() =>
            void updateRuntimePreference({
              model: null,
              reasoning_effort: null
            })
          }
        >
          {i18nText('appShell', 'auto.assistant_reset_defaults')}
        </Button>
      </AssistantSettingsModal>
    </>
  );
  return inline ? content : createPortal(content, document.body);
}
