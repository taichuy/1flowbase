import { expect, test } from 'vitest';
import { collectTreeSearchItems, findMatchingParentKeys, toTreeData } from '../host-infrastructure-memory-tree';

function node(node_ref: string, label: string, depth: number, has_children = false) {
  return { node_ref, label, depth, has_children, inspection_path: [node_ref] };
}

test('finds distinct parents in traversal order without matching unloaded descendants', () => {
  const roots = [node('z', 'Cache root', 0, true), node('a', 'Other', 0, true), node('not-loaded', 'Later', 0, true)];
  const children = {
    z: [node('z1', 'CACHE list', 1), node('z2', 'HTTP Cache', 1)],
    a: [node('a1', 'Cache map', 1), node('a2', 'Disk', 1)]
  };
  const items = collectTreeSearchItems(toTreeData(roots, children, ''));
  expect(findMatchingParentKeys(items, 'cache')).toEqual(['z', 'a']);
  expect(findMatchingParentKeys(items, 'disk')).toEqual(['a']);
  expect(findMatchingParentKeys(items, 'unknown')).toEqual([]);
});
