import { expect, test } from 'vitest';
import type { SettingsRoleApplicationScopeKindNode as Node } from '../../../api/identity-access/roles';
import { projectScopeTree } from '../scope-tree';

const leaf = (kind: NonNullable<Node['kind']>): Node => ({
  kind,
  key: kind,
  label: kind,
  children: [],
  application_type: 'workflow',
  workflow_trigger_type: null
});
const group = (key: string, children: Node[]): Node => ({
  ...leaf('workflow_event'),
  key,
  label: key,
  kind: null,
  children
});

test('postorder totals match a descendant scan for all subsets, preserving server order', () => {
  const leaves = [
    leaf('workflow_event'),
    leaf('workflow_schedule'),
    leaf('workflow_extension')
  ];
  const inner = group('inner', leaves.slice(1));
  const outer = group('outer', [leaves[0], inner]);
  for (let mask = 0; mask < 8; mask++) {
    const selected = new Set(
      leaves.filter((_, i) => mask & (1 << i)).map((node) => node.kind)
    );
    const count = (node: Node): number =>
      Number(selected.has(node.kind)) +
      node.children.reduce((sum, child) => sum + count(child), 0);
    const { treeData, leafEntries, allGroupKeys } = projectScopeTree(
      [outer],
      (kind) => selected.has(kind)
    );
    expect(allGroupKeys).toEqual(['outer', 'inner']);
    expect(leafEntries.map((entry) => entry.kind)).toEqual(
      leaves.map((node) => node.kind)
    );
    expect(treeData[0].restrictedCount).toBe(count(outer));
    expect(treeData[0].children?.[1].restrictedCount).toBe(count(inner));
  }
});
