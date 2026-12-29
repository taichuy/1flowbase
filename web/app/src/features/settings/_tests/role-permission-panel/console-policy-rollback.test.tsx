import { act, fireEvent, screen, waitFor } from '@testing-library/react';
import { expect, test } from 'vitest';
import type { SettingsRoleConsolePolicy } from '../../api/identity-access/roles';
import { consolePolicyCatalog, deferred } from './fixtures';
import {
  permissionsApi,
  renderPanel,
  rolesApi
} from './role-permission-panel.fixtures';

test('shows the console policy draft while saving and restores the persisted group on rejection', async () => {
  const persistedGroup = {
    kind: 'settings_feature',
    group_id: 'settings.roll-back',
    enabled: true,
    strategy: 'custom',
    operations: [
      { operation_id: 'rollback.view', kind: 'simple', enabled: true }
    ]
  } satisfies SettingsRoleConsolePolicy['groups'][number];
  permissionsApi.fetchSettingsConsolePolicyCatalog.mockResolvedValue(
    consolePolicyCatalog([
      {
        kind: persistedGroup.kind,
        group_id: persistedGroup.group_id,
        settings_feature_id: null,
        label: '受控权限组',
        description: '',
        operations: [
          {
            operation_id: 'rollback.view',
            summary: 'Inspect',
            description: '',
            order: 1,
            route: { method: 'GET', path: '/api/console/fixture' },
            full_profile: { kind: 'simple', enabled: true },
            allowed_row_scopes: [],
            authorization: { kind: 'simple' }
          }
        ]
      }
    ])
  );
  rolesApi.fetchSettingsRoleConsolePolicy.mockResolvedValue({
    role_code: 'member',
    groups: [persistedGroup]
  });
  let rejectSave!: (error: Error) => void;
  rolesApi.replaceSettingsRoleConsolePolicy.mockReturnValueOnce(
    new Promise<void>((_, reject) => {
      rejectSave = reject;
    })
  );

  renderPanel();

  const toggle = () => screen.getByRole('switch', { name: '受控权限组 启用' });
  await waitFor(() => expect(toggle()).toBeChecked());
  rolesApi.fetchSettingsRoleConsolePolicy.mockClear();

  fireEvent.click(toggle());

  await waitFor(() =>
    expect(rolesApi.replaceSettingsRoleConsolePolicy.mock.calls).toEqual([
      [
        'member',
        { groups: [{ ...persistedGroup, enabled: false }] },
        'csrf-123'
      ]
    ])
  );
  expect(toggle()).not.toBeChecked();
  expect(toggle()).toBeDisabled();

  await act(async () => {
    rejectSave(new Error('forbidden'));
  });

  await screen.findByText('权限配置更新失败');
  await waitFor(() => expect(toggle()).toBeChecked());
  expect(toggle()).toBeEnabled();
  expect(rolesApi.fetchSettingsRoleConsolePolicy).not.toHaveBeenCalled();
  expect(rolesApi.replaceSettingsRoleConsolePolicy).toHaveBeenCalledTimes(1);
});

test('keeps the directory mounted and prevents stale writes during a role switch', async () => {
  const group = {
    kind: 'settings_feature',
    group_id: 'settings.roles',
    enabled: true,
    strategy: 'full',
    operations: []
  } as const;
  const catalog = consolePolicyCatalog([
    {
      kind: group.kind,
      group_id: group.group_id,
      settings_feature_id: null,
      label: '角色目录',
      description: '',
      operations: []
    }
  ]);
  const member = (await rolesApi.fetchSettingsRoles())[0];
  rolesApi.fetchSettingsRoles.mockResolvedValue([
    member,
    { ...member, code: 'other', name: 'Other' }
  ]);
  const second = deferred<SettingsRoleConsolePolicy>();
  const directory = deferred<typeof catalog>();
  permissionsApi.fetchSettingsConsolePolicyCatalog.mockReturnValue(
    directory.promise
  );
  rolesApi.fetchSettingsRoleConsolePolicy.mockImplementation((code) =>
    code === 'member'
      ? Promise.resolve({ role_code: code, groups: [group] })
      : second.promise
  );
  renderPanel();
  const other = await screen.findByRole('button', { name: /Other/ });
  expect(rolesApi.fetchSettingsRoleFrontstageRoutes).not.toHaveBeenCalled();
  await act(async () => directory.resolve(catalog));
  const toggle = await screen.findByRole('switch', { name: /角色目录/ });
  await waitFor(() => expect(toggle).toBeChecked());
  fireEvent.click(other);
  expect(toggle).toBeInTheDocument();
  expect(toggle).toBeDisabled();
  fireEvent.click(toggle);
  expect(rolesApi.replaceSettingsRoleConsolePolicy).not.toHaveBeenCalled();
  await act(async () => second.resolve({ role_code: 'other', groups: [] }));
  await waitFor(() => expect(toggle).toBeEnabled());
  expect(toggle).not.toBeChecked();
  fireEvent.click(toggle);
  await waitFor(() =>
    expect(rolesApi.replaceSettingsRoleConsolePolicy).toHaveBeenCalledWith(
      'other',
      expect.anything(),
      'csrf-123'
    )
  );
});
