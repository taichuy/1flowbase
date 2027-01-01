import { render, screen } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';

import { appI18n } from '../../../../../shared/i18n/app-i18n';
import { buildSettingsModelProviderInstances } from '../../../_tests/model-provider-test-fixtures';
import { ModelProviderInstancesTable } from '../ModelProviderInstancesTable';
import { buildFieldLabel } from '../model-provider-instance-config';

afterEach(async () => {
  await appI18n.changeLanguage('zh_Hans');
});

test.each([
  { locale: 'zh_Hans', protocol: 'API 协议', labels: ['就绪', '已禁用', '无效'] },
  { locale: 'en_US', protocol: 'API protocol', labels: ['ready', 'Disabled', 'Invalid'] }
])('$locale translates provider fields and statuses without changing unknown values', async ({ locale, protocol, labels }) => {
  await appI18n.changeLanguage(locale);
  expect.soft(buildFieldLabel('api_protocol')).toBe(protocol);
  expect(buildFieldLabel('vendor_field')).toBe('vendor_field');

  const [instance] = buildSettingsModelProviderInstances();
  const table = (status: string) => (
    <ModelProviderInstancesTable
      instances={[{ ...instance, status }]}
      onToggleIncludedInMain={vi.fn()}
      onEdit={vi.fn()}
      onRefreshCandidates={vi.fn()}
      onRefreshModels={vi.fn()}
      onDelete={vi.fn()}
    />
  );
  const { rerender } = render(table('vendor_status'));
  expect(screen.getByText('vendor_status')).toBeInTheDocument();
  for (const [index, status] of ['ready', 'disabled', 'invalid'].entries()) {
    rerender(table(status));
    expect.soft(screen.queryByText(labels[index])).toBeInTheDocument();
  }
});
