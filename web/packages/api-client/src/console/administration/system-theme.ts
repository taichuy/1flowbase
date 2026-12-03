import type {
  ActiveSystemTheme,
  SystemThemePreset,
  SystemThemePresetInput
} from '../../public/system-metadata';
import { apiFetch } from '../../transport';

const path = '/api/console/settings/themes';
const presetPath = (themeId: string) =>
  `${path}/${encodeURIComponent(themeId)}`;

export function listConsoleSystemThemes() {
  return apiFetch<SystemThemePreset[]>({ path });
}

export function createConsoleSystemTheme(
  body: SystemThemePresetInput,
  csrfToken: string
) {
  return apiFetch<SystemThemePreset>({ path, method: 'POST', body, csrfToken });
}

export function updateConsoleSystemTheme(
  themeId: string,
  body: SystemThemePresetInput,
  csrfToken: string
) {
  return apiFetch<SystemThemePreset>({
    path: presetPath(themeId),
    method: 'PUT',
    body,
    csrfToken
  });
}

export function deleteConsoleSystemTheme(themeId: string, csrfToken: string) {
  return apiFetch<void>({
    path: presetPath(themeId),
    method: 'DELETE',
    csrfToken
  });
}

export function activateConsoleSystemTheme(themeId: string, csrfToken: string) {
  return apiFetch<ActiveSystemTheme>({
    path: `${presetPath(themeId)}/activate`,
    method: 'POST',
    csrfToken
  });
}
