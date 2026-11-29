import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { BlockStudioWorkspace } from '../BlockStudioWorkspace';

test('keeps canonical rail order and clamps the live keyboard width when the window shrinks', () => {
  const changeSection = vi.fn();
  const editor = <textarea aria-label="Editor" />;
  const view = (width: number) => (
    <BlockStudioWorkspace
      activeSection="interfaces"
      editor={editor}
      onSectionChange={changeSection}
      renderResource={() => <div>Interface resource</div>}
      sections={['interfaces', 'code']}
      windowWidth={width}
    />
  );
  const { rerender } = render(view(1000));
  const buttons = within(screen.getByRole('navigation')).getAllByRole('button');
  expect(buttons).toHaveLength(2);
  fireEvent.click(buttons[0]!);
  fireEvent.click(buttons[1]!);
  expect(changeSection.mock.calls).toEqual([['code'], ['interfaces']]);

  const splitter = screen.getByRole('separator');
  expect(splitter).toHaveAttribute('tabindex', '0');
  expect(splitter).toHaveAttribute('aria-orientation', 'vertical');
  expect(splitter).toHaveAttribute('aria-valuemin', '260');
  fireEvent.keyDown(splitter, { key: 'ArrowLeft' });
  expect(splitter).toHaveAttribute('aria-valuenow', '360');
  rerender(view(900));
  expect(splitter).toHaveAttribute('aria-valuenow', '360');
  rerender(view(700));
  expect(splitter).toHaveAttribute('aria-valuenow', '328');
  expect(splitter).toHaveAttribute('aria-valuemax', '328');
  fireEvent.keyDown(splitter, { key: 'Home' });
  expect(splitter).toHaveAttribute('aria-valuenow', '260');
});
