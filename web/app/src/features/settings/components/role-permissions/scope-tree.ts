import type { DataNode } from 'antd/es/tree';
import type {
  SettingsRoleApplicationKind,
  SettingsRoleApplicationScopeKindNode
} from '../../api/identity-access/roles';

interface LeafEntry {
  kind: SettingsRoleApplicationKind;
  key: string;
  label: string;
  parentLabel: string | null;
}

export interface TreeMetaNode extends DataNode {
  key: string;
  node: SettingsRoleApplicationScopeKindNode;
  restrictedCount: number;
  children?: TreeMetaNode[];
}

export function projectScopeTree(
  nodes: SettingsRoleApplicationScopeKindNode[],
  restricted: (kind: SettingsRoleApplicationKind) => boolean
) {
  const leafEntries: LeafEntry[] = [];
  const allGroupKeys: string[] = [];
  function visit(
    node: SettingsRoleApplicationScopeKindNode,
    parentLabel: string | null
  ): TreeMetaNode {
    const { key, kind, label } = node;
    if (kind) leafEntries.push({ kind, key, label, parentLabel });
    const children: TreeMetaNode[] = [];
    let restrictedCount = kind && restricted(kind) ? 1 : 0;
    if (node.children.length) allGroupKeys.push(key);
    for (const child of node.children) {
      const entry = visit(child, label);
      restrictedCount += entry.restrictedCount;
      children.push(entry);
    }
    return {
      key,
      node,
      selectable: Boolean(kind),
      restrictedCount,
      children: children.length ? children : undefined
    };
  }
  const treeData = nodes.map((node) => visit(node, null));
  return { treeData, leafEntries, allGroupKeys };
}
