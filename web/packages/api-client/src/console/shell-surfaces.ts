import { apiFetch, apiFetchBlob } from '../transport';
import type { ConsolePluginSettingsCodeModule } from './administration/ui-management';

export interface ConsoleShellSurfaceMenuEntry {
  slot: 'account_menu';
  label: string;
  label_zh?: string | null;
  icon?: 'compass' | 'book' | 'bulb' | 'question' | 'rocket' | 'appstore' | null;
}

export interface ConsoleShellSurfaceSummary {
  surface_id: string;
  plugin_code: string;
  plugin_version: string;
  contribution_code: string;
  slot: 'global_overlay';
  title: string;
  title_zh?: string | null;
  menu_entry?: ConsoleShellSurfaceMenuEntry | null;
  source_sha256: string;
}

export interface ConsoleShellSurfaceDocument extends ConsoleShellSurfaceSummary {
  source: string;
  language: 'jsx' | 'tsx';
  code_modules: ConsolePluginSettingsCodeModule[];
}

const root = '/api/console/shell-surfaces';

export const fetchConsoleShellSurfaces = (signal?: AbortSignal) =>
  apiFetch<{ items: ConsoleShellSurfaceSummary[] }>({ path: root, signal });

export const fetchConsoleShellSurfaceDocument = (surface_id: string, signal?: AbortSignal) =>
  apiFetch<ConsoleShellSurfaceDocument>({
    path: `${root}/document?${new URLSearchParams({ surface_id })}`,
    signal
  });

export async function fetchConsoleShellSurfaceModuleAsset(
  surface_id: string,
  plugin_version: string,
  sha256: string,
  signal?: AbortSignal
): Promise<ArrayBuffer> {
  const { blob } = await apiFetchBlob({
    path: `${root}/module-asset?${new URLSearchParams({ surface_id, plugin_version, sha256 })}`,
    signal
  });
  return blob.arrayBuffer();
}

export interface ShellTemplateTargetQuery {
  template_id: string;
  source_page_id: string;
  source_block_id?: string;
}

export interface ShellTemplateTarget {
  path: string;
  block_id: string | null;
}

export function fetchShellTemplateTarget(query: ShellTemplateTargetQuery, signal?: AbortSignal) {
  const params = new URLSearchParams({
    template_id: query.template_id,
    source_page_id: query.source_page_id
  });
  if (query.source_block_id) params.set('source_block_id', query.source_block_id);
  return apiFetch<ShellTemplateTarget>({ path: `${root}/template-target?${params}`, signal });
}
