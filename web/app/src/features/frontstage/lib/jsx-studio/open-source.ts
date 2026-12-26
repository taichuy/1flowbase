import {
  fetchFrontstageBlockNode,
  fetchFrontstageBlockNodeCode
} from '../../api/block-tree';

// A click owns one snapshot, shared by both mounts in StrictMode. Settle failures
// even if the user navigates away before the drawer can consume the snapshot.
export async function openStudioSource(
  workspaceId: string,
  pageId: string,
  blockId: string
) {
  try {
    const [detail, code] = await Promise.all([
      fetchFrontstageBlockNode(workspaceId, pageId, blockId),
      fetchFrontstageBlockNodeCode(workspaceId, pageId, blockId)
    ]);
    return { ok: true, detail, code } as const;
  } catch (error) {
    return { ok: false, error } as const;
  }
}

export type StudioSource = ReturnType<typeof openStudioSource>;
