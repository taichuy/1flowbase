import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import { resetAuthStore } from '../../../../state/auth-store';
import { preferenceWriteCases, setPreferenceActor } from '../../../../test/fixtures/preference-auth';
import { UserPreferenceVditorEditor } from '../UserPreferenceVditorEditor';

const capture = vi.hoisted(() => ({ canPersist: undefined as (() => boolean) | undefined }));
vi.mock('@1flowbase/rich-text', () => ({
  VditorEditor: (props: { value: string; canPersistModePreference?: () => boolean }) => {
    capture.canPersist = props.canPersistModePreference;
    return <p>{props.value}</p>;
  }
}));
vi.mock('@1flowbase/api-client/auth', async (original) => ({
  ...(await original<typeof import('@1flowbase/api-client/auth')>()),
  // In this fixture, a grant exists only when setPreferenceActor seeded it.
  evaluateConsoleAccess: async (codes: string[]) => ({
    allowed: Object.fromEntries(codes.map((code) => [code, false])),
    policy_fingerprint: 'fixture-policy'
  })
}));

afterEach(() => {
  cleanup();
  resetAuthStore();
});
test.each(preferenceWriteCases)(
  'binds the editor capability to the host projection rather than a caller override: $name',
  async ({ actor, canPersist }) => {
    setPreferenceActor(actor);
    await act(async () => {
      render(<UserPreferenceVditorEditor value="Readable editor content" onChange={vi.fn()}
        canPersistModePreference={() => true} />);
    });
    expect(screen.getByText('Readable editor content')).toBeVisible();
    expect(capture.canPersist?.()).toBe(canPersist);
  }
);
test('an existing editor capability follows revoked and newly granted operations', async () => {
  setPreferenceActor({ role: 'root', permissions: [] });
  render(<UserPreferenceVditorEditor value="Draft" onChange={vi.fn()} />);
  const canPersist = capture.canPersist!;
  expect(canPersist()).toBe(true);
  await act(async () => {
    setPreferenceActor({ role: 'member', permissions: ['patch_me'] });
  });
  expect(canPersist()).toBe(false);
  await act(async () => {
    setPreferenceActor({ role: 'member', permissions: ['patch_me_meta'] });
  });
  expect(canPersist()).toBe(true);
});
