import { expect, test } from 'vitest';
import { mobilePages } from '../../features/frontstage/api/mobile-pages';
import type { FrontstagePageTreeNode } from '../../features/frontstage/api/page-tree';
test('routes visible nested pages through their existing topbar slug only', () => {
  const nodes = [
    {
      id: 'root',
      placement: 'topbar',
      kind: 'group',
      slug: 'sales',
      children: [
        { id: 'g', kind: 'group', children: [{ id: 'a', kind: 'page' }] },
        { is_hidden: true, children: [{ id: 'b', kind: 'page' }] }
      ]
    },
    { kind: 'page', id: 'c', placement: 'topbar', slug: 'inbox' }
  ] as FrontstagePageTreeNode[];
  expect([...mobilePages(nodes).values()].map((p) => p.path)).toEqual([
    '/sales/pages/a',
    '/inbox'
  ]);
});
