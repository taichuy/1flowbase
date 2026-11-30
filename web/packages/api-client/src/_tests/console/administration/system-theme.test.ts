import { afterEach, expect, test, vi } from 'vitest';

import { deleteConsoleSystemTheme } from '../../../console/administration/system-theme';

afterEach(() => vi.restoreAllMocks());

test('DELETE sends the console CSRF token and accepts an empty 204 response', async () => {
  const fetchMock = vi
    .spyOn(globalThis, 'fetch')
    .mockResolvedValue(new Response(null, { status: 204 }));
  await expect(
    deleteConsoleSystemTheme('theme-id', 'theme-csrf')
  ).resolves.toBeUndefined();
  expect(fetchMock).toHaveBeenCalledWith(
    expect.stringMatching(/\/api\/console\/settings\/themes\/theme-id$/),
    expect.objectContaining({
      method: 'DELETE',
      credentials: 'include',
      headers: { 'x-csrf-token': 'theme-csrf' }
    })
  );
});
