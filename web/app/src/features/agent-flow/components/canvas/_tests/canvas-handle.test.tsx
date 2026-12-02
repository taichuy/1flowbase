import { fireEvent, render, screen } from '@testing-library/react';
import {
  Position,
  ReactFlow,
  ReactFlowProvider,
  type Node,
  type NodeProps
} from '@xyflow/react';
import { createRef, type MouseEventHandler, type Ref } from 'react';
import { expect, test, vi } from 'vitest';

import { CanvasHandle } from '../CanvasHandle';

type HandleNode = Node<
  {
    handleRef: Ref<HTMLDivElement>;
    onMouseDown: MouseEventHandler<HTMLDivElement>;
  },
  'handleFixture'
>;

function HandleFixture({ data }: NodeProps<HandleNode>) {
  return (
    <CanvasHandle
      ref={data.handleRef}
      id="input"
      type="target"
      position={Position.Left}
      isConnectable={false}
      isConnectableStart={false}
      onMouseDown={data.onMouseDown}
      data-testid="canvas-handle"
    />
  );
}

const nodeTypes = { handleFixture: HandleFixture };

test('forwards its ref and props to the real XYFlow handle', () => {
  const ref = createRef<HTMLDivElement>();
  const onMouseDown = vi.fn();
  const node: HandleNode = {
    id: 'fixture-node',
    type: 'handleFixture',
    position: { x: 0, y: 0 },
    width: 100,
    height: 40,
    data: { handleRef: ref, onMouseDown }
  };

  const { unmount } = render(
    <ReactFlowProvider>
      <ReactFlow defaultNodes={[node]} nodeTypes={nodeTypes} />
    </ReactFlowProvider>
  );

  const handle = screen.getByTestId('canvas-handle');
  expect(handle).toBeInstanceOf(HTMLDivElement);
  expect(ref.current).toBe(handle);
  expect(handle).toHaveAttribute('data-nodeid', 'fixture-node');
  expect(handle).toHaveAttribute('data-handleid', 'input');
  expect(handle).toHaveAttribute('data-handlepos', Position.Left);
  expect(handle).toHaveClass('react-flow__handle', 'target');
  expect(handle).not.toHaveClass('connectable');
  expect(handle).not.toHaveClass('connectablestart');

  fireEvent.mouseDown(handle, { button: 0 });
  expect(onMouseDown).toHaveBeenCalledTimes(1);

  unmount();
  expect(ref.current).toBeNull();
});
