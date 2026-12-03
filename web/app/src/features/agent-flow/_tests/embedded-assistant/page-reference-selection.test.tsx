import { act, fireEvent, render, screen } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import { describe, expect, test } from 'vitest';

import { useAssistantPageReferenceSelection } from '../../components/embedded-assistant/useAssistantPageReferenceSelection';
import { pageReferenceByteLength } from '../../components/debug-console/conversation/page-reference-presentation';

type SelectionSnapshot = Pick<
  ReturnType<typeof useAssistantPageReferenceSelection>,
  'selecting' | 'references' | 'error'
>;

function SelectionHarness({
  active = true,
  onCommit,
  maxBytes = 65_536,
  maxCount = 5,
  maxTotalBytes = 65_536,
  pageKey = '/logs'
}: {
  active?: boolean;
  onCommit?: (snapshot: SelectionSnapshot) => void;
  maxBytes?: number;
  maxCount?: number;
  maxTotalBytes?: number;
  pageKey?: string;
}) {
  const selection = useAssistantPageReferenceSelection({
    active,
    duplicateMessage: '该元素已引用',
    maxBytes,
    maxCount,
    maxTotalBytes,
    pageKey,
    selectionHint: '选择页面区域',
    tooManyMessage: (max) => `count > ${max}`,
    tooLargeMessage: (actual, max) => `${actual} > ${max}`,
    totalTooLargeMessage: (actual, max) => `total ${actual} > ${max}`,
    unsupportedIsolatedFrameMessage: '隔离区块暂不支持内部元素引用'
  });
  useLayoutEffect(() => {
    onCommit?.({
      selecting: selection.selecting,
      references: selection.references,
      error: selection.error
    });
  });
  return (
    <div>
      <div data-testid="outer-div">
        <span data-testid="inner-span">内容</span>
        <button data-testid="second-element">重试</button>
      </div>
      <div data-assistant-page-reference-chrome="true">
        <button onClick={selection.startSelection}>开始选择</button>
      </div>
      <div data-testid="selected-html">
        {selection.references.map((reference, index) => (
          <div key={reference.outer_html}>
            <span>{reference.outer_html}</span>
            <button onClick={() => selection.removeReference(index)}>
              删除 {index + 1}
            </button>
          </div>
        ))}
      </div>
      <span data-testid="selection-error">{selection.error ?? ''}</span>
    </div>
  );
}

describe('assistant page reference selection', () => {
  test('reports UTF-8 bytes for the reference summary', () => {
    expect(pageReferenceByteLength('<div>中文</div>')).toBe(17);
  });

  test('AC-001 selects the actual rendered element and Escape cancels without selecting assistant chrome', () => {
    render(<SelectionHarness />);
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    expect(
      document.querySelector('[data-testid="assistant-page-reference-outline"]')
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(
      document.querySelector('[data-testid="assistant-page-reference-outline"]')
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('inner-span'));
    expect(screen.getByTestId('selected-html')).toHaveTextContent(
      '<span data-testid="inner-span">内容</span>'
    );
  });

  test('AC-002 rejects oversized HTML without truncation and clears a draft on page change', () => {
    const { rerender } = render(<SelectionHarness pageKey="/logs" />);
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('inner-span'));
    expect(screen.getByTestId('selected-html')).not.toBeEmptyDOMElement();

    rerender(<SelectionHarness pageKey="/monitoring" />);
    expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();

    rerender(<SelectionHarness maxBytes={10} pageKey="/monitoring" />);
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('inner-span'));
    expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();
    expect(screen.getByTestId('selection-error')).toHaveTextContent(/> 10/);
  });

  test.each([
    { name: 'changing page', pageKey: '/monitoring', active: true },
    { name: 'closing the assistant', pageKey: '/logs', active: false }
  ])(
    'resets ownership on the first commit when $name',
    ({ pageKey, active }) => {
      const commits: SelectionSnapshot[] = [];
      const onCommit = (snapshot: SelectionSnapshot) => commits.push(snapshot);
      const { rerender } = render(<SelectionHarness onCommit={onCommit} />);
      const target = screen.getByTestId('inner-span');
      const start = screen.getByRole('button', { name: '开始选择' });
      const previousCursor = document.body.style.cursor;
      const previousUserSelect = document.body.style.userSelect;
      const frame = document.createElement('iframe');
      frame.setAttribute('sandbox', '');
      document.body.append(frame);

      try {
        fireEvent.click(start);
        fireEvent.click(target);
        fireEvent.click(start);
        rerender(<SelectionHarness maxCount={1} onCommit={onCommit} />);
        fireEvent.click(start);
        expect(commits.at(-1)).toMatchObject({
          selecting: true,
          references: [{ outer_html: target.outerHTML }],
          error: 'count > 1'
        });
        expect(
          screen.getByTestId('assistant-page-reference-outline')
        ).toBeInTheDocument();
        expect(screen.getByText('选择页面区域')).toBeInTheDocument();
        expect(
          screen.getByTestId('assistant-page-reference-isolated-frame-overlay')
        ).toBeInTheDocument();
        expect(document.body).toHaveStyle({
          cursor: 'crosshair',
          userSelect: 'none'
        });

        commits.length = 0;
        rerender(
          <SelectionHarness
            pageKey={pageKey}
            active={active}
            maxCount={1}
            onCommit={onCommit}
          />
        );
        expect(commits[0]).toEqual({
          selecting: false,
          references: [],
          error: null
        });
        expect(screen.getByTestId('inner-span')).toBe(target);
        expect(
          screen.queryByTestId('assistant-page-reference-outline')
        ).not.toBeInTheDocument();
        expect(screen.queryByText('选择页面区域')).not.toBeInTheDocument();
        expect(
          screen.queryByTestId(
            'assistant-page-reference-isolated-frame-overlay'
          )
        ).not.toBeInTheDocument();
        expect(document.body.style.cursor).toBe(previousCursor);
        expect(document.body.style.userSelect).toBe(previousUserSelect);
        expect(fireEvent.click(target)).toBe(true);
        expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();

        rerender(<SelectionHarness onCommit={onCommit} />);
        expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();
        expect(screen.getByTestId('selection-error')).toBeEmptyDOMElement();
      } finally {
        frame.remove();
      }
    }
  );

  test.each([true, false])(
    'only the first click in a batch is captured (first accepted: %s)',
    (accepted) => {
      render(<SelectionHarness maxBytes={64} />);
      const first = screen.getByTestId(
        accepted ? 'second-element' : 'outer-div'
      );
      const second = screen.getByTestId('inner-span');
      fireEvent.click(screen.getByRole('button', { name: '开始选择' }));

      const click = (target: HTMLElement) =>
        target.dispatchEvent(
          new MouseEvent('click', { bubbles: true, cancelable: true })
        );
      let secondAllowed = false;
      act(() => {
        expect(click(first)).toBe(false);
        secondAllowed = click(second);
      });

      if (accepted) {
        expect(screen.getByTestId('selected-html')).toHaveTextContent(
          first.outerHTML
        );
        expect(screen.getByTestId('selected-html')).not.toHaveTextContent(
          second.outerHTML
        );
        expect(screen.getByTestId('selection-error')).toBeEmptyDOMElement();
      } else {
        expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();
        expect(screen.getByTestId('selection-error')).toHaveTextContent(/> 64/);
      }
      expect(secondAllowed).toBe(true);
      expect(
        screen.queryByTestId('assistant-page-reference-outline')
      ).not.toBeInTheDocument();
    }
  );

  test('AC-003 selects the deepest rendered element inside an open ShadowRoot', () => {
    render(<SelectionHarness />);
    const host = document.createElement('section');
    const shadowRoot = host.attachShadow({ mode: 'open' });
    const heading = document.createElement('h1');
    heading.textContent = '区块标题';
    shadowRoot.append(heading);
    document.body.append(host);

    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(heading);

    expect(screen.getByTestId('selected-html')).toHaveTextContent(
      '<h1>区块标题</h1>'
    );
    host.remove();
  });

  test('AC-004 rejects an isolated iframe instead of referencing its outer element', () => {
    render(<SelectionHarness />);
    const iframe = document.createElement('iframe');
    iframe.setAttribute('sandbox', 'allow-scripts');
    document.body.append(iframe);

    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    const iframeOverlay = screen.getByTestId(
      'assistant-page-reference-isolated-frame-overlay'
    );
    fireEvent.click(iframeOverlay);

    expect(screen.getByTestId('selected-html')).toBeEmptyDOMElement();
    expect(screen.getByTestId('selection-error')).toHaveTextContent(
      '隔离区块暂不支持内部元素引用'
    );
    expect(
      document.querySelector('[data-testid="assistant-page-reference-outline"]')
    ).not.toBeInTheDocument();
    iframe.remove();
  });

  test('AC-007 appends references in selection order, rejects duplicates, and removes one draft', () => {
    render(<SelectionHarness />);
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('inner-span'));
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('second-element'));

    expect(screen.getByTestId('selected-html')).toHaveTextContent(
      '<span data-testid="inner-span">内容</span>'
    );
    expect(screen.getByTestId('selected-html')).toHaveTextContent(
      '<button data-testid="second-element">重试</button>'
    );

    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('second-element'));
    expect(screen.getByTestId('selection-error')).toHaveTextContent(
      '该元素已引用'
    );

    fireEvent.click(screen.getByRole('button', { name: '删除 1' }));
    expect(screen.getByTestId('selected-html')).not.toHaveTextContent(
      '<span data-testid="inner-span">内容</span>'
    );
    expect(screen.getByTestId('selected-html')).toHaveTextContent(
      '<button data-testid="second-element">重试</button>'
    );
  });

  test('AC-008 enforces the settings count and total byte limits', () => {
    const { rerender } = render(<SelectionHarness maxCount={1} />);
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('inner-span'));
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    expect(screen.getByTestId('selection-error')).toHaveTextContent(
      'count > 1'
    );

    rerender(
      <SelectionHarness
        maxCount={5}
        maxTotalBytes={pageReferenceByteLength(
          '<span data-testid="inner-span">内容</span>'
        )}
        pageKey="/monitoring"
      />
    );
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('inner-span'));
    fireEvent.click(screen.getByRole('button', { name: '开始选择' }));
    fireEvent.click(screen.getByTestId('second-element'));
    expect(screen.getByTestId('selection-error')).toHaveTextContent(/total/);
    expect(screen.getByTestId('selected-html')).not.toHaveTextContent(
      '<button data-testid="second-element">重试</button>'
    );
  });
});
