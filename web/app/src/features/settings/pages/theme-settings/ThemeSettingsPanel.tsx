import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import type {
  ActiveSystemTheme,
  SystemMetadata,
  SystemThemePreset,
  SystemThemePresetInput
} from '@1flowbase/api-client';
import { deriveSystemTheme } from '@1flowbase/ui/theme-derivation';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, App, Button, Popconfirm, Table, Tag, Typography } from 'antd';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';

import { systemMetadataQueryKey } from '../../../../shared/api/system-metadata';
import {
  DataTableRowActions,
  type DataTableRowAction
} from '../../../../shared/ui/data-table/DataTableRowActions';
import { useAuthStore } from '../../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../../state/navigation-query-scope';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import {
  syncActiveSystemTheme,
  useSystemThemeStore
} from '../../../../state/system-theme-store';
import {
  activateConsoleSystemTheme,
  createConsoleSystemTheme,
  deleteConsoleSystemTheme,
  listConsoleSystemThemes,
  systemThemesQueryKey,
  updateConsoleSystemTheme
} from '../../api/system/system-theme';
import { SettingsSectionSurface } from '../../components/SettingsSectionSurface';
import { ThemePresetDrawer } from './ThemePresetDrawer';
import { themePresetInput } from './theme-preset-input';

import './theme-settings.css';

const prefix = '1fb:st:';
function readCachedSystemThemes(scope: string): SystemThemePreset[] | undefined {
  try { return JSON.parse(sessionStorage.getItem(prefix + scope) ?? 'null') ?? undefined; }
  catch { return undefined; }
}

function writeCachedSystemThemes(scope: string, themes: SystemThemePreset[]) {
  try {
    for (const key of Object.keys(sessionStorage)) {
      if (key.startsWith(prefix) && key !== prefix + scope) sessionStorage.removeItem(key);
    }
    sessionStorage.setItem(prefix + scope, JSON.stringify(themes));
  } catch { /* Optional reload snapshot. */ }
}

type Editor = { themeId?: string; initialValues: SystemThemePresetInput };

function ThemePresetActions({
  actions,
  onDelete
}: {
  actions: DataTableRowAction[];
  onDelete: () => void;
}) {
  const { t } = useTranslation('settings');
  const [confirming, setConfirming] = useState(false);
  const deleteAction = actions.find(({ key }) => key === 'delete');
  const rowActions = (
    <DataTableRowActions
      actions={actions.map((action) =>
        action === deleteAction
          ? { ...action, onClick: () => setConfirming(true) }
          : action
      )}
      moreAriaLabel={t('auto.more')}
    />
  );

  if (!deleteAction || deleteAction.disabled) return rowActions;
  return (
    <Popconfirm
      open={confirming}
      trigger="click"
      onOpenChange={(open) => {
        if (!open) setConfirming(false);
      }}
      title={t('theme_settings.delete_confirm')}
      okText={t('auto.delete')}
      okButtonProps={{ danger: true }}
      cancelText={t('auto.cancel')}
      onCancel={() => setConfirming(false)}
      onConfirm={() => {
        setConfirming(false);
        onDelete();
      }}
    >
      <span className="theme-settings__action-anchor">{rowActions}</span>
    </Popconfirm>
  );
}

export function ThemeSettingsPanel() {
  const { t } = useTranslation('settings');
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const can = useConsoleOperationAccess();
  const canCreate = can('system.theme.create');
  const canUpdate = can('system.theme.update');
  const canDelete = can('system.theme.delete');
  const canActivate = can('system.theme.activate');
  const scope = useAuthStore(selectNavigationQueryScope);
  const activeTheme = useSystemThemeStore((state) => state.activeTheme);
  const previewing = useSystemThemeStore(
    (state) => state.previewTheme !== null
  );
  const [editor, setEditor] = useState<Editor | null>(null);
  const [livePreview, setLivePreview] = useState(true);
  const query = useQuery({
    queryKey: [...systemThemesQueryKey, scope],
    staleTime: 60_000,
    placeholderData: () => readCachedSystemThemes(scope),
    queryFn: async () => {
      const themes = await listConsoleSystemThemes();
      if (scope === selectNavigationQueryScope(useAuthStore.getState())) writeCachedSystemThemes(scope, themes);
      return themes;
    }
  });

  function openEditor(next: Editor) {
    setLivePreview(true);
    setEditor(next);
  }
  function stopPreview() {
    setLivePreview(false);
  }
  function closeEditor() {
    stopPreview();
    setEditor(null);
  }
  async function commitTheme(active_theme: ActiveSystemTheme) {
    await queryClient.cancelQueries({ queryKey: systemMetadataQueryKey });
    syncActiveSystemTheme(active_theme);
    queryClient.setQueryData<Partial<SystemMetadata>>(
      systemMetadataQueryKey,
      (metadata) => ({ ...metadata, active_theme })
    );
    void queryClient.invalidateQueries({ queryKey: systemMetadataQueryKey });
  }
  const refreshPresets = () =>
    queryClient.invalidateQueries({ queryKey: systemThemesQueryKey });
  const reportError = () => {
    void message.error(t('theme_settings.write_failed'));
  };
  const save = useMutation({
    mutationFn: ({
      themeId,
      input
    }: {
      themeId?: string;
      input: SystemThemePresetInput;
    }) =>
      themeId
        ? updateConsoleSystemTheme(themeId, input, csrfToken ?? '')
        : createConsoleSystemTheme(input, csrfToken ?? ''),
    async onSuccess(preset, { themeId }) {
      if (themeId && preset.is_active) await commitTheme(preset);
      closeEditor();
      void message.success(t('theme_settings.saved'));
      await refreshPresets();
    },
    onError: reportError
  });
  const activate = useMutation({
    mutationFn: (themeId: string) =>
      activateConsoleSystemTheme(themeId, csrfToken ?? ''),
    async onSuccess(theme) {
      await commitTheme(theme);
      void message.success(t('theme_settings.activated'));
      await refreshPresets();
    },
    onError: reportError
  });
  const remove = useMutation({
    mutationFn: (themeId: string) =>
      deleteConsoleSystemTheme(themeId, csrfToken ?? ''),
    async onSuccess() {
      void message.success(t('theme_settings.deleted'));
      await refreshPresets();
    },
    onError: reportError
  });
  const busy = save.isPending || activate.isPending || remove.isPending;
  const presetName = (preset: SystemThemePreset) =>
    preset.is_builtin ? t('theme_settings.default_name') : preset.name;
  function actionsFor(preset: SystemThemePreset): DataTableRowAction[] {
    const actions: DataTableRowAction[] = [];
    if (!preset.is_active && canActivate)
      actions.push({
        key: 'activate',
        label: t('auto.enabled'),
        disabled: busy,
        onClick: () => activate.mutate(preset.id)
      });
    if (!preset.is_builtin && canUpdate)
      actions.push({
        key: 'edit',
        label: t('auto.edit'),
        disabled: busy,
        onClick: () =>
          openEditor({
            themeId: preset.id,
            initialValues: themePresetInput(
              preset,
              preset.name,
              preset.description
            )
          })
      });
    if (canCreate)
      actions.push({
        key: 'copy',
        label: preset.is_builtin
          ? t('theme_settings.copy_builtin')
          : t('auto.copy'),
        disabled: busy,
        onClick: () =>
          openEditor({
            initialValues: themePresetInput(
              preset,
              t('theme_settings.copy_name', { name: presetName(preset) }).slice(
                0,
                60
              ),
              preset.description
            )
          })
      });
    if (!preset.is_builtin && canDelete)
      actions.push({
        key: 'delete',
        label: t('auto.delete'),
        danger: true,
        disabled: busy || preset.is_active,
        tooltip: preset.is_active
          ? t('theme_settings.active_delete_disabled')
          : undefined
      });
    return actions;
  }

  return (
    <SettingsSectionSurface heightMode="fill">
      <div className="theme-settings">
        <header className="theme-settings__header">
          <div>
            <Typography.Title level={4}>
              {t('theme_settings.title')}
            </Typography.Title>
            <Typography.Paragraph type="secondary">
              {t('theme_settings.intro')}
            </Typography.Paragraph>
          </div>
          {canCreate && (
            <Button
              type="primary"
              icon={<PlusOutlined aria-hidden="true" />}
              disabled={busy}
              onClick={() => openEditor({ initialValues: themePresetInput(activeTheme ?? undefined) })}
            >
              {t('theme_settings.create')}
            </Button>
          )}
        </header>
        {previewing && (
          <Alert
            type="info"
            showIcon
            title={t('theme_settings.preview_active')}
            action={
              <Button size="small" onClick={stopPreview}>
                {t('theme_settings.exit_preview')}
              </Button>
            }
          />
        )}
        {query.isError ? (
          <Alert
            type="error"
            showIcon
            title={t('theme_settings.load_failed')}
            action={
              <Button onClick={() => void query.refetch()}>
                {t('system_settings.retry')}
              </Button>
            }
          />
        ) : (
          <Table<SystemThemePreset>
            rowKey="id"
            size="middle"
            loading={query.isPending}
            dataSource={query.data}
            pagination={false}
            scroll={{ x: 640 }}
            columns={[
              {
                title: t('theme_settings.name'),
                key: 'name',
                render: (_, preset) => (
                  <div className="theme-settings__preset">
                    <div
                      className="theme-settings__swatches"
                      aria-hidden="true"
                    >
                      {[
                        preset.primary_color,
                        preset.accent_color,
                        deriveSystemTheme(preset).cssVars['--bg-page']
                      ].map((color, index) => (
                        <span
                          key={index}
                          className="theme-settings__swatch"
                          style={{ background: color }}
                        />
                      ))}
                    </div>
                    <div>
                      <Typography.Text strong>
                        {presetName(preset)}
                      </Typography.Text>
                      <Typography.Text
                        type="secondary"
                        className="theme-settings__detail"
                      >
                        {preset.is_builtin
                          ? t('theme_settings.default_note')
                          : preset.description}
                      </Typography.Text>
                    </div>
                  </div>
                )
              },
              {
                title: t('theme_settings.palette'),
                key: 'palette',
                render: (_, preset) => (
                  <>
                    <span className="theme-settings__hex">
                      <span>{preset.primary_color}</span> /{' '}
                      <span>{preset.accent_color}</span>
                    </span>
                    <Typography.Text
                      type="secondary"
                      className="theme-settings__detail"
                    >
                      {preset.surface_tint_mode === 'auto' ? (
                        t('theme_settings.tint_auto')
                      ) : (
                        <span className="theme-settings__hex">
                          {preset.bg_page}
                        </span>
                      )}
                      {' · '}
                      {preset.button_style === 'soft'
                        ? t('theme_settings.button_soft')
                        : t('theme_settings.button_solid')}
                    </Typography.Text>
                  </>
                )
              },
              {
                title: t('auto.status'),
                key: 'status',
                render: (_, preset) =>
                  preset.is_active ? (
                    <Tag color="success">{t('auto.enabled_alt')}</Tag>
                  ) : (
                    <Typography.Text type="secondary">
                      {t('auto.not_enabled')}
                    </Typography.Text>
                  )
              },
              {
                title: t('auto.operation'),
                key: 'actions',
                render: (_, preset) => (
                  <ThemePresetActions
                    actions={actionsFor(preset)}
                    onDelete={() => remove.mutate(preset.id)}
                  />
                )
              }
            ]}
          />
        )}
        {editor && (
          <ThemePresetDrawer
            initialValues={editor.initialValues}
            editing={Boolean(editor.themeId)}
            livePreview={livePreview}
            onPreviewChange={setLivePreview}
            saving={save.isPending}
            onClose={closeEditor}
            onSave={(input) => save.mutate({ themeId: editor.themeId, input })}
          />
        )}
      </div>
    </SettingsSectionSurface>
  );
}
