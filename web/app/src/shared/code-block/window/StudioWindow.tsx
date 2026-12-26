import { Button, Modal } from 'antd';
import {
  createContext,
  useContext,
  useEffectEvent,
  useLayoutEffect,
  useState,
  type ReactNode
} from 'react';
import { i18nText } from '../../i18n/text';
import { LoadingState } from '../../ui/loading-state/LoadingState';
import { WindowWorkspaceWindow } from '../../ui/window-workspace/WindowWorkspaceWindow';
import {
  fitWindowWorkspaceRect,
  getWindowWorkspaceViewport
} from '../../ui/window-workspace/window-workspace-geometry';
import { WindowWorkspaceProvider } from '../../ui/window-workspace/WindowWorkspaceProvider';
import {
  useOptionalWindowWorkspace,
  useWindowWorkspace
} from '../../ui/window-workspace/window-workspace-context';
import {
  closeWindowWorkspaceEntry,
  type WindowWorkspaceRect
} from '../../ui/window-workspace/window-workspace-state';
import { BlockStudioWindowHeader } from './BlockStudioWindowHeader';
import './studio-window.css';

const INITIAL_WINDOW_RECT: WindowWorkspaceRect = {
  left: 120,
  top: 64,
  width: 1080,
  height: 680
};

interface StudioWindowProps {
  open: boolean;
  standalone?: boolean;
  windowId: string;
  testId: string;
  owner: string;
  onClose: () => void;
  children: ReactNode;
}

interface StudioFrame {
  width: number;
  visible: boolean;
  setOpening?: (opening: boolean) => void;
  header: (status: string, toolbar: ReactNode) => ReactNode;
  setDirty: (id: string, dirty: boolean) => void;
}
const FrameContext = createContext<StudioFrame | null>(null);
export function useStudioFrame() {
  return useContext(FrameContext);
}

export function StudioWindow(props: StudioWindowProps) {
  const workspace = useOptionalWindowWorkspace();
  if (workspace) return <StudioFrameWindow {...props} />;
  return (
    <WindowWorkspaceProvider>
      <StudioFrameWindow {...props} />
    </WindowWorkspaceProvider>
  );
}

function isMobileViewport() {
  return window.innerWidth <= 600;
}

function StudioFrameWindow({
  open,
  standalone,
  owner,
  windowId,
  onClose,
  testId,
  children
}: StudioWindowProps) {
  const {
    activate,
    close,
    open: openWindow,
    setDirty,
    setRect,
    state: windowWorkspaceState,
    toggleMaximized
  } = useWindowWorkspace();
  const [mobile, setMobile] = useState(isMobileViewport);
  const windowEntry = windowWorkspaceState.windows.find(
    (entry) => entry.id === windowId
  );
  const maximizeOnMobile = useEffectEvent(() => {
    if (!windowEntry?.maximized) toggleMaximized(windowId, viewportRect());
  });

  useLayoutEffect(() => {
    if (!open) {
      close(windowId);
      return;
    }
    openWindow({
      id: windowId,
      owner,
      parent_id: null,
      rect: INITIAL_WINDOW_RECT,
      dirty: false
    });
    if (isMobileViewport()) maximizeOnMobile();
    return () => close(windowId);
  }, [close, open, openWindow, owner, windowId]);

  useLayoutEffect(() => {
    // A toggle is not idempotent: handle only the crossing into mobile,
    // retaining the workspace's restore rect on the way back to desktop.
    let narrow = isMobileViewport();
    const resize = () => {
      const next = isMobileViewport();
      if (next === narrow) return;
      narrow = next;
      setMobile(next);
      if (next && open) maximizeOnMobile();
    };
    window.addEventListener('resize', resize);
    return () => window.removeEventListener('resize', resize);
  }, [open]);

  const requestClose = () => {
    const closing = closeWindowWorkspaceEntry(
      windowWorkspaceState,
      windowId
    ).closed;
    const finishClose = () => {
      close(windowId);
      onClose();
    };
    if (!closing.some((entry) => entry.dirty)) {
      finishClose();
      return;
    }
    Modal.confirm({
      title: i18nText('frontstage', 'auto.unsaved_close_title'),
      content: i18nText('frontstage', 'auto.unsaved_close_description'),
      onOk: finishClose
    });
  };

  // Keep the controller mounted across close/reopen. The workspace owns the
  // rect and z-index throughout the hand-off from pending to loaded content.
  const visible = Boolean(open && windowEntry);
  const [opening, setOpening] = useState(false);
  const rect = windowEntry?.rect ?? INITIAL_WINDOW_RECT;
  const frame: StudioFrame = {
    width: rect.width,
    visible,
    setOpening: standalone ? undefined : setOpening,
    setDirty,
    header: (status, toolbar) =>
      open &&
      windowEntry && (
        <BlockStudioWindowHeader
          closeLabel={i18nText('frontstage', 'auto.close')}
          maximized={windowEntry.maximized}
          maximizeLabel={i18nText('frontstage', 'auto.maximize_window')}
          mobile={mobile}
          restoreLabel={i18nText('frontstage', 'auto.restore_window')}
          status={status}
          title={i18nText('frontstage', 'auto.jsx_studio')}
          toolbar={toolbar}
          onClose={requestClose}
          onToggleMaximized={() => toggleMaximized(windowId, viewportRect())}
        />
      )
  };
  return (
    <FrameContext.Provider value={frame}>
      <div
        hidden={!visible}
        style={visible ? { display: 'contents' } : undefined}
      >
        <WindowWorkspaceWindow
          active={
            windowEntry?.z_index ===
            Math.max(
              ...windowWorkspaceState.windows.map((entry) => entry.z_index)
            )
          }
          bodyClassName="frontstage-jsx-studio__window-body"
          className="frontstage-jsx-studio frontstage-jsx-studio--window"
          dragHandleSelector="[data-window-drag-handle='true']"
          initialRect={() => rect}
          minHeight={320}
          minWidth={320}
          rect={rect}
          resizeLabel={() => i18nText('frontstage', 'auto.resize_jsx_studio')}
          testId={testId}
          title={i18nText('frontstage', 'auto.jsx_studio')}
          zIndex={1050 + (windowEntry?.z_index ?? 0)}
          onActivate={() => activate(windowId)}
          onRectChange={(nextRect) => {
            if (visible) setRect(windowId, nextRect);
          }}
        >
          {visible && opening && (
            <>
              {frame.header('', null)}
              <LoadingState compact className="loading-state--panel" />
            </>
          )}
          <div
            className="frontstage-jsx-studio__content"
            aria-hidden={opening}
            inert={opening}
          >
            {children}
          </div>
        </WindowWorkspaceWindow>
      </div>
    </FrameContext.Provider>
  );
}

export function StudioPending({ retry }: { retry?: () => void }) {
  const frame = useStudioFrame();
  const setOpening = frame?.setOpening;
  useLayoutEffect(() => {
    if (retry) return;
    setOpening?.(true);
    return () => setOpening?.(false);
  }, [retry, setOpening]);
  if (!frame?.visible || !retry) return null;
  return (
    <>
      {frame.header('', null)}
      <div className="frontstage-jsx-studio__opening" role="alert">
        {i18nText('frontstage', 'auto.code_load_or_save_failed')}
        <Button
          aria-label={i18nText('frontstage', 'auto.retry')}
          onClick={retry}
        >
          {i18nText('frontstage', 'auto.retry')}
        </Button>
      </div>
    </>
  );
}

function viewportRect(): WindowWorkspaceRect {
  const viewport = getWindowWorkspaceViewport();
  return fitWindowWorkspaceRect(
    {
      left: viewport.left,
      top: viewport.top,
      width: viewport.width,
      height: viewport.height
    },
    320,
    320,
    viewport
  );
}
