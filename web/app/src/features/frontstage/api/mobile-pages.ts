import type { FrontstagePageTreeNode } from './page-tree';
export function mobilePages(nodes: FrontstagePageTreeNode[]) {
  const pages = new Map<
    string,
    { path: string; node: FrontstagePageTreeNode; parents: string[] }
  >();
  function visit(
    node: FrontstagePageTreeNode,
    root: string,
    parents: string[],
    top = false
  ) {
    if (node.is_hidden) return;
    if (node.kind === 'page')
      pages.set(node.id, {
        node,
        path: top ? root : `${root}/pages/${node.id}`,
        parents
      });
    for (const child of node.children ?? [])
      visit(child, root, node.title ? [...parents, node.title] : parents);
  }
  for (const node of nodes)
    if (node.placement === 'topbar' && node.slug)
      visit(node, `/${encodeURIComponent(node.slug)}`, [], true);
  return pages;
}
