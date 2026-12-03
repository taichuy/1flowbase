import type { ConsoleAssistantPageReference } from '@1flowbase/api-client';
import { useCallback, useEffect, useState } from 'react';

const ASSISTANT_CHROME_SELECTOR =
  '.embedded-agent-assistant-preview, [data-assistant-page-reference-chrome="true"]';

function byteLength(value: string) {
  return new TextEncoder().encode(value).byteLength;
}

type SelectionState = {
  scope: { active: boolean; pageKey: string };
  selecting: symbol | null;
  references: ConsoleAssistantPageReference[];
  error: string | null;
};

function createSelectionState(
  active: boolean,
  pageKey: string
): SelectionState {
  return {
    scope: { active, pageKey },
    selecting: null,
    references: [],
    error: null
  };
}

export function useAssistantPageReferenceSelection({
  active,
  duplicateMessage,
  maxBytes,
  maxCount,
  maxTotalBytes,
  pageKey,
  selectionHint,
  tooManyMessage,
  tooLargeMessage,
  totalTooLargeMessage,
  unsupportedIsolatedFrameMessage
}: {
  active: boolean;
  duplicateMessage: string;
  maxBytes: number;
  maxCount: number;
  maxTotalBytes: number;
  pageKey: string;
  selectionHint: string;
  tooManyMessage: (maxCount: number) => string;
  tooLargeMessage: (actualBytes: number, maxBytes: number) => string;
  totalTooLargeMessage: (actualBytes: number, maxBytes: number) => string;
  unsupportedIsolatedFrameMessage: string;
}) {
  const [state, setState] = useState(() =>
    createSelectionState(active, pageKey)
  );
  const { scope, selecting, references, error } = state;
  if (scope.active !== active || scope.pageKey !== pageKey) {
    // React retries this render before committing any draft from the old scope.
    setState(createSelectionState(active, pageKey));
  }

  const updateScope = useCallback(
    (transition: (current: SelectionState) => SelectionState) => {
      setState((current) =>
        current.scope === scope ? transition(current) : current
      );
    },
    [scope]
  );
  const cancelSelection = useCallback(() => {
    updateScope((current) =>
      current.selecting === null ? current : { ...current, selecting: null }
    );
  }, [updateScope]);
  const clearReferences = useCallback(() => {
    updateScope((current) => ({ ...current, error: null, references: [] }));
  }, [updateScope]);
  const removeReference = useCallback(
    (index: number) => {
      updateScope((current) => ({
        ...current,
        error: null,
        references: current.references.filter(
          (_reference, referenceIndex) => referenceIndex !== index
        )
      }));
    },
    [updateScope]
  );
  const startSelection = useCallback(() => {
    if (!active || maxBytes <= 0 || maxCount <= 0 || maxTotalBytes <= 0) {
      return;
    }
    const batch = Symbol();
    updateScope((current) =>
      current.references.length >= maxCount
        ? { ...current, error: tooManyMessage(maxCount) }
        : { ...current, error: null, selecting: current.selecting ?? batch }
    );
  }, [active, maxBytes, maxCount, maxTotalBytes, tooManyMessage, updateScope]);

  useEffect(() => {
    if (!selecting) return;

    const outline = document.createElement('div');
    outline.className = 'embedded-agent-assistant-page-reference-outline';
    outline.dataset.assistantPageReferenceChrome = 'true';
    outline.dataset.testid = 'assistant-page-reference-outline';
    const hint = document.createElement('div');
    hint.className = 'embedded-agent-assistant-page-reference-hint';
    hint.dataset.assistantPageReferenceChrome = 'true';
    hint.textContent = selectionHint;
    document.body.append(outline, hint);

    const previousCursor = document.body.style.cursor;
    const previousUserSelect = document.body.style.userSelect;
    document.body.style.cursor = 'crosshair';
    document.body.style.userSelect = 'none';

    const isIsolatedIframe = (element: Element) => {
      if (!(element instanceof HTMLIFrameElement)) return false;
      const sandboxTokens = element
        .getAttribute('sandbox')
        ?.split(/\s+/)
        .filter(Boolean);
      return Boolean(
        sandboxTokens && !sandboxTokens.includes('allow-same-origin')
      );
    };
    const isolatedFrameOverlays = new Map<Element, HTMLIFrameElement>();
    document
      .querySelectorAll<HTMLIFrameElement>('iframe[sandbox]')
      .forEach((iframe) => {
        if (
          !isIsolatedIframe(iframe) ||
          iframe.closest(ASSISTANT_CHROME_SELECTOR)
        ) {
          return;
        }
        const rect = iframe.getBoundingClientRect();
        const overlay = document.createElement('div');
        overlay.dataset.testid =
          'assistant-page-reference-isolated-frame-overlay';
        Object.assign(overlay.style, {
          cursor: 'not-allowed',
          height: `${rect.height}px`,
          left: `${rect.left}px`,
          position: 'fixed',
          top: `${rect.top}px`,
          width: `${rect.width}px`,
          zIndex: '2147483599'
        });
        isolatedFrameOverlays.set(overlay, iframe);
        document.body.append(overlay);
      });

    const selectedElement = (event: MouseEvent) => {
      const pathElements = event
        .composedPath()
        .filter((node): node is Element => node instanceof Element);
      if (
        pathElements.some((element) =>
          element.matches(ASSISTANT_CHROME_SELECTOR)
        )
      ) {
        return null;
      }
      const deepestElement = pathElements[0];
      return (
        isolatedFrameOverlays.get(deepestElement) ?? deepestElement ?? null
      );
    };
    let finished = false;
    const handleMove = (event: MouseEvent) => {
      if (finished) return;
      const element = selectedElement(event);
      if (!element || isIsolatedIframe(element)) {
        outline.hidden = true;
        return;
      }
      const rect = element.getBoundingClientRect();
      outline.hidden = false;
      Object.assign(outline.style, {
        height: `${rect.height}px`,
        left: `${rect.left}px`,
        top: `${rect.top}px`,
        width: `${rect.width}px`
      });
    };
    const handleClick = (event: MouseEvent) => {
      if (finished) return;
      const element = selectedElement(event);
      if (!element) return;
      // Consume the click synchronously, even before React commits and cleans up.
      finished = true;
      event.preventDefault();
      event.stopPropagation();
      const nextReference = isIsolatedIframe(element)
        ? null
        : {
            page_url: window.location.href,
            page_title: document.title,
            outer_html: element.outerHTML
          };
      updateScope((current) => {
        if (current.selecting !== selecting) return current;
        const finish = (error: string) => ({
          ...current,
          selecting: null,
          error
        });
        if (!nextReference) return finish(unsupportedIsolatedFrameMessage);

        const actualBytes = byteLength(nextReference.outer_html);
        if (actualBytes > maxBytes) {
          return finish(tooLargeMessage(actualBytes, maxBytes));
        }
        if (
          current.references.some(
            (reference) =>
              reference.page_url === nextReference.page_url &&
              reference.outer_html === nextReference.outer_html
          )
        ) {
          return finish(duplicateMessage);
        }
        if (current.references.length >= maxCount) {
          return finish(tooManyMessage(maxCount));
        }
        const totalBytes = current.references.reduce(
          (total, reference) => total + byteLength(reference.outer_html),
          actualBytes
        );
        if (totalBytes > maxTotalBytes) {
          return finish(totalTooLargeMessage(totalBytes, maxTotalBytes));
        }
        return {
          ...current,
          selecting: null,
          references: [...current.references, nextReference],
          error: null
        };
      });
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (!finished && event.key === 'Escape') {
        finished = true;
        event.preventDefault();
        updateScope((current) =>
          current.selecting === selecting
            ? { ...current, selecting: null }
            : current
        );
      }
    };

    document.addEventListener('mousemove', handleMove, true);
    document.addEventListener('click', handleClick, true);
    document.addEventListener('keydown', handleKeyDown, true);
    return () => {
      document.removeEventListener('mousemove', handleMove, true);
      document.removeEventListener('click', handleClick, true);
      document.removeEventListener('keydown', handleKeyDown, true);
      outline.remove();
      hint.remove();
      isolatedFrameOverlays.forEach((_iframe, overlay) => overlay.remove());
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousUserSelect;
    };
  }, [
    duplicateMessage,
    maxBytes,
    maxCount,
    maxTotalBytes,
    selecting,
    selectionHint,
    tooManyMessage,
    tooLargeMessage,
    totalTooLargeMessage,
    unsupportedIsolatedFrameMessage,
    updateScope
  ]);

  return {
    cancelSelection,
    clearReferences,
    error,
    references,
    removeReference,
    selecting: selecting !== null,
    startSelection
  };
}
