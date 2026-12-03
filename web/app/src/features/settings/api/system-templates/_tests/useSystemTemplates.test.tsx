import type { PropsWithChildren } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { useSystemTemplates } from '../useSystemTemplates';

const api = vi.hoisted(() => ({
  downloadSystemTemplate: vi.fn().mockResolvedValue({ archive_base64: 'UEsDBA==' }),
  exportSystemTemplateArchive: vi.fn().mockResolvedValue({ archive_base64: 'UEsDBA==', file_name: 'application-template.zip' }),
  previewSystemTemplate: vi.fn().mockResolvedValue({ valid: true }),
  installSystemTemplate: vi.fn().mockResolvedValue({ installed: true })
}));
vi.mock('@1flowbase/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@1flowbase/api-client')>()),
  ...api
}));

test('only installation invalidates the shared template catalog prefix', async () => {
  const client = new QueryClient();
  const catalog = ['settings', 'system-templates', 'catalog'];
  const demo = [...catalog, 'applications-demo', { q: 'wiki' }];
  const unrelated = ['settings', 'roles'];
  for (const key of [catalog, demo, unrelated]) client.setQueryData(key, []);
  const wrapper = ({ children }: PropsWithChildren) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  const { result, unmount } = renderHook(() => useSystemTemplates(false), { wrapper });
  const selection = { page_ids: [], application_ids: [], data_model_ids: [], theme_preset_ids: ['theme-1'], mcp_instance_ids: [], i18n_keys: [] };
  const reference = { catalog_id: 'applications-demo:example/wiki', release_version: 2 };
  const archive = { archive_base64: 'UEsDBA==' };
  try {
    await act(async () => {
      await expect(result.current.exportMutation.mutateAsync(selection)).resolves.toEqual({ ...archive, file_name: 'application-template.zip' });
      await expect(result.current.downloadMutation.mutateAsync(reference)).resolves.toEqual(archive);
      await expect(result.current.previewMutation.mutateAsync(archive)).resolves.toEqual({ valid: true });
    });
    expect(api.downloadSystemTemplate).toHaveBeenCalledExactlyOnceWith(reference, '');
    expect(api.installSystemTemplate).not.toHaveBeenCalled();
    expect([catalog, demo, unrelated].map((key) => client.getQueryState(key)?.isInvalidated)).toEqual([false, false, false]);

    await act(async () => {
      await expect(result.current.installMutation.mutateAsync(archive)).resolves.toEqual({ installed: true });
    });
    expect(api.installSystemTemplate).toHaveBeenCalledExactlyOnceWith(archive, '');
    expect([catalog, demo, unrelated].map((key) => client.getQueryState(key)?.isInvalidated)).toEqual([true, true, false]);
  } finally {
    unmount();
    client.clear();
  }
});
