import type { SystemThemePresetInput } from '@1flowbase/api-client';
import {
  applyThemeCssVars,
  DEFAULT_SYSTEM_THEME_SEED,
  deriveSystemTheme
} from '@1flowbase/ui/theme-derivation';
import {
  Button,
  ColorPicker,
  ConfigProvider,
  Form,
  Input,
  Segmented,
  Space,
  Switch,
  Typography
} from 'antd';
import { useId, useLayoutEffect, useMemo, type CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';

import { ResizableDrawer } from '../../../../shared/ui/resizable-drawer/ResizableDrawer';
import { useSystemThemeStore } from '../../../../state/system-theme-store';

const primaryColors = [
  '#00ab73',
  '#0f766e',
  '#1d4ed8',
  '#4f46e5',
  '#7c3aed',
  '#ea580c',
  '#e11d48',
  '#334155'
];
const accentColors = [
  '#1677ff',
  '#2563eb',
  '#0ea5e9',
  '#0891b2',
  '#7c3aed',
  '#d97706',
  '#db2777'
];
const surfaceColors = [
  '#f4f8f5',
  '#f8fafc',
  '#f5f7ff',
  '#faf8f5',
  '#fdf6f7',
  '#ffffff'
];

function ThemeColorPicker({
  id,
  value,
  onChange,
  label,
  presets,
  disabled
}: {
  id?: string;
  value?: string;
  onChange?: (value: string) => void;
  label: string;
  presets: string[];
  disabled: boolean;
}) {
  const { t } = useTranslation('settings');
  return (
    <ColorPicker
      value={value}
      onChange={(color) => onChange?.(color.toHexString().toLowerCase())}
      disabled={disabled}
      disabledAlpha
      disabledFormat
      format="hex"
      showText
      presets={[{ label: t('theme_settings.color_presets'), colors: presets }]}
    >
      {/* The default picker trigger is a div. Use a keyboard-accessible button. */}
      <Button id={id} disabled={disabled} aria-label={label}>
        <span
          aria-hidden="true"
          className="theme-settings__swatch"
          style={{ background: value }}
        />
        <span className="theme-settings__hex">{value}</span>
      </Button>
    </ColorPicker>
  );
}

function clearPreview() {
  const { activeTheme, previewTheme, setPreviewTheme } =
    useSystemThemeStore.getState();
  if (!previewTheme) return;
  setPreviewTheme(null);
  // Restore the document even when the drawer and its provider unmount together.
  applyThemeCssVars(deriveSystemTheme(activeTheme).cssVars);
}

export function ThemePresetDrawer({
  initialValues,
  editing,
  livePreview,
  onPreviewChange,
  saving,
  onSave,
  onClose
}: {
  initialValues: SystemThemePresetInput;
  editing: boolean;
  livePreview: boolean;
  onPreviewChange: (checked: boolean) => void;
  saving: boolean;
  onSave: (input: SystemThemePresetInput) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation('settings');
  const formId = useId();
  const [form] = Form.useForm<SystemThemePresetInput>();
  const setPreviewTheme = useSystemThemeStore((state) => state.setPreviewTheme);
  const primary =
    Form.useWatch('primary_color', form) ?? initialValues.primary_color;
  const accent =
    Form.useWatch('accent_color', form) ?? initialValues.accent_color;
  const tintMode =
    Form.useWatch('surface_tint_mode', form) ?? initialValues.surface_tint_mode;
  const page = Form.useWatch('bg_page', form) ?? initialValues.bg_page;
  const button =
    Form.useWatch('button_style', form) ?? initialValues.button_style;
  const seed = useMemo(
    () => ({
      id: 'preview',
      is_builtin: false,
      primary_color: primary,
      accent_color: accent,
      surface_tint_mode: tintMode,
      bg_page: tintMode === 'custom' ? page : null,
      button_style: button
    }),
    [primary, accent, tintMode, page, button]
  );
  const preview = useMemo(() => deriveSystemTheme(seed), [seed]);

  useLayoutEffect(() => {
    if (livePreview) setPreviewTheme(seed);
    else clearPreview();
  }, [livePreview, seed, setPreviewTheme]);
  useLayoutEffect(() => clearPreview, []);

  return (
    <ResizableDrawer
      open
      title={
        editing ? t('theme_settings.edit_title') : t('theme_settings.create')
      }
      defaultWidth={520}
      onClose={onClose}
      resizeLabel={t('theme_settings.resize_drawer')}
      footer={
        <Space className="theme-settings__drawer-footer">
          <Button onClick={onClose}>{t('auto.cancel')}</Button>
          <Button
            type="primary"
            htmlType="submit"
            form={formId}
            loading={saving}
          >
            {t('auto.save')}
          </Button>
        </Space>
      }
    >
      <div
        className="theme-settings__preview"
        style={preview.cssVars as CSSProperties}
      >
        <div className="theme-settings__preview-header">
          <Typography.Text strong>
            {t('theme_settings.preview')}
          </Typography.Text>
          <label className="theme-settings__preview-switch">
            <Switch
              size="small"
              checked={livePreview}
              onChange={onPreviewChange}
              aria-label={t('theme_settings.preview_on_page')}
            />
            {t('theme_settings.preview_on_page')}
          </label>
        </div>
        <ConfigProvider theme={preview.antdTheme}>
          <Space wrap>
            <Button type="primary">{t('theme_settings.sample_primary')}</Button>
            <Button>{t('theme_settings.sample_secondary')}</Button>
            <Input
              className="theme-settings__sample-input"
              size="small"
              aria-label={t('theme_settings.sample_input')}
              placeholder={t('theme_settings.sample_input')}
            />
            <span className="theme-settings__sample-nav">
              {t('theme_settings.sample_nav')}
            </span>
            <span className="theme-settings__sample-accent">
              {t('theme_settings.sample_accent')}
            </span>
          </Space>
        </ConfigProvider>
      </div>
      <Form<SystemThemePresetInput>
        id={formId}
        form={form}
        layout="vertical"
        initialValues={initialValues}
        disabled={saving}
        onFinish={(values) =>
          onSave({
            ...values,
            bg_page:
              values.surface_tint_mode === 'custom' ? values.bg_page : null
          })
        }
      >
        <Form.Item
          name="name"
          label={t('theme_settings.name')}
          rules={[
            {
              required: true,
              whitespace: true,
              message: t('theme_settings.name_required')
            }
          ]}
        >
          <Input maxLength={60} />
        </Form.Item>
        <Form.Item name="description" label={t('theme_settings.description')}>
          <Input.TextArea rows={2} maxLength={200} />
        </Form.Item>
        <div className="theme-settings__color-fields">
          <Form.Item
            name="primary_color"
            label={t('theme_settings.primary_color')}
          >
            <ThemeColorPicker
              label={t('theme_settings.primary_color')}
              presets={primaryColors}
              disabled={saving}
            />
          </Form.Item>
          <Form.Item
            name="accent_color"
            label={t('theme_settings.accent_color')}
          >
            <ThemeColorPicker
              label={t('theme_settings.accent_color')}
              presets={accentColors}
              disabled={saving}
            />
          </Form.Item>
        </div>
        <Form.Item
          name="surface_tint_mode"
          label={t('theme_settings.surface_tint')}
        >
          <Segmented
            options={[
              { value: 'auto', label: t('theme_settings.tint_auto') },
              { value: 'custom', label: t('theme_settings.tint_custom') }
            ]}
          />
        </Form.Item>
        {tintMode === 'custom' && (
          <Form.Item name="bg_page" label={t('theme_settings.page_color')}>
            <ThemeColorPicker
              label={t('theme_settings.page_color')}
              presets={surfaceColors}
              disabled={saving}
            />
          </Form.Item>
        )}
        <Form.Item name="button_style" label={t('theme_settings.button_style')}>
          <Segmented
            options={[
              { value: 'soft', label: t('theme_settings.button_soft') },
              { value: 'solid', label: t('theme_settings.button_solid') }
            ]}
          />
        </Form.Item>
      </Form>
    </ResizableDrawer>
  );
}

export function themePresetInput(
  seed = DEFAULT_SYSTEM_THEME_SEED,
  name = '',
  description = ''
): SystemThemePresetInput {
  const {
    primary_color,
    accent_color,
    surface_tint_mode,
    bg_page,
    button_style
  } = seed;
  return {
    name,
    description,
    primary_color,
    accent_color,
    surface_tint_mode,
    button_style,
    bg_page: bg_page ?? deriveSystemTheme(seed).cssVars['--bg-page']
  };
}
