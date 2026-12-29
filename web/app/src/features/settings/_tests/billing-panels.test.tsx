import { seedAccessFixture } from '../../../test/fixtures/console-access';
import '../../../test/fixtures/rc-util-unique-ids';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { createTestMemoryRouter } from '../../../test/renderers/create-test-memory-router';
import { beforeAll, beforeEach, describe, expect, test, vi } from 'vitest';

const billingApi = vi.hoisted(() => ({
  settingsPricingRulesQueryKey: ['settings', 'billing', 'pricing-rules'],
  settingsPricingCatalogQueryKey: vi.fn((filter) => [
    'settings',
    'billing',
    'pricing-catalog',
    filter
  ]),
  settingsCreditAccountsQueryKey: ['settings', 'billing', 'credit-accounts'],
  settingsCreditLedgerQueryKey: vi.fn((userId?: string) => [
    'settings',
    'billing',
    'credit-ledger',
    userId ?? 'all'
  ]),
  listSettingsPricingRules:
    vi.fn<typeof import('../api/billing').listSettingsPricingRules>(),
  createSettingsPricingRule: vi.fn(),
  updateSettingsPricingRule: vi.fn(),
  deleteSettingsPricingRule: vi.fn(),
  getSettingsPricingCatalog: vi.fn(),
  importSettingsPricingCatalog: vi.fn(),
  pricingSyncJob: vi.fn(),
  settingsPricingTargetsQueryKey: () => ['settings', 'billing', 'pricing-targets', {}],
  listSettingsCreditAccounts: vi.fn(),
  listSettingsCreditLedger: vi.fn(),
  executeSettingsCreditCommand: vi.fn()
}));

const membersApi = vi.hoisted(() => ({
  settingsMembersQueryKey: ['settings', 'members'],
  fetchSettingsMembers: vi.fn()
}));

vi.mock('../api/billing', () => billingApi);
vi.mock('../api/identity-access/members', () => membersApi);

import { AppProviders } from '../../../app/AppProviders';
import {
  appI18n,
  loadApplicationI18nResources
} from '../../../shared/i18n/app-i18n';
import { resetAuthStore, useAuthStore } from '../../../state/auth-store';
import { CreditManagementPanel } from '../components/billing/CreditManagementPanel';
import { PricingCatalogPanel } from '../components/billing/PricingCatalogPanel';
import { PricingRulesPanel } from '../components/billing/PricingRulesPanel';

function authenticate() {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: {
      id: 'root-user',
      account: 'root',
      effective_display_role: 'root',
      current_workspace_id: 'workspace-1'
    },
    me: {
      id: 'root-user',
      account: 'root',
      email: 'root@example.com',
      phone: null,
      nickname: 'Root',
      name: 'Root',
      avatar_url: null,
      introduction: '',
      effective_display_role: 'root',
      policy_fingerprint: 'fixture-policy'
    }
  });
}

async function renderWithProviders(node: ReactNode) {
  return render(<AppProviders>{await createTestMemoryRouter(node)}</AppProviders>);
}

describe('billing settings panels', () => {
  beforeAll(async () => {
    await loadApplicationI18nResources();
  });

  beforeEach(() => {
    vi.clearAllMocks();
    resetAuthStore();
    authenticate();
    billingApi.listSettingsPricingRules.mockResolvedValue({
      items: [
        {
          id: 'rule-1',
          provider_code: 'openai',
          upstream_model_id: 'gpt-test',
          input_token_unit_size: 1_000,
          input_token_unit_price: '0.000000000000000000',
          output_token_unit_size: 1_000_000,
          output_token_unit_price: '5',
          cache_hit_token_unit_size: 1_000_000_000,
          cache_hit_token_unit_price: '0.000001000000000000',
          currency_code: 'USD',
          effective_from: '2026-01-01T00:00:00Z',
          effective_to: null,
          timezone: 'UTC',
          weekday_mask: 127,
          local_time_start: null,
          local_time_end: null,
          priority: 0,
          enabled: true,
          cache_write_token_unit_size: 1_000_000,
          cache_write_token_unit_price: '12.5',
          rules: [],
          source_kind: 'manual',
          source_catalog_id: null,
          source_version: null,
          source_checksum: null,
          extensions: {},
          created_by: 'root-user',
          created_at: '2026-08-17T00:00:00Z',
          updated_at: '2026-08-17T00:00:00Z'
        }
      ],
      total_count: 1,
      page: 1,
      page_size: 20
    });
    billingApi.getSettingsPricingCatalog.mockResolvedValue({
      schema_version: '1flowbase.model-pricing-page/v2',
      catalog_version: '2026-08-18.1',
      currency_code: 'USD',
      items: [
        {
          id: '10000000-0000-4000-8000-000000000001',
          provider_code: 'zero',
          upstream_model_id: 'any',
          input_token_unit_size: 1_000_000,
          input_token_unit_price: '0',
          output_token_unit_size: 1_000_000,
          output_token_unit_price: '0',
          cache_hit_token_unit_size: 1_000_000,
          cache_hit_token_unit_price: '0',
          currency_code: 'USD',
          effective_from: '2026-08-17T00:00:00Z',
          effective_to: null,
          timezone: 'UTC',
          weekday_mask: 127,
          local_time_start: null,
          local_time_end: null,
          priority: 0,
          enabled: true,
          cache_write_token_unit_size: 1_000_000,
          cache_write_token_unit_price: '12.5',
          rules: [],
          source_kind: 'official',
          source_catalog_id: '10000000-0000-4000-8000-000000000001',
          source_version: '2026-08-18.1',
          source_checksum: `sha256:${'a'.repeat(64)}`,
          extensions: {}
        }
      ],
      total_count: 1,
      page: 1,
      page_size: 20
    });
    billingApi.importSettingsPricingCatalog.mockResolvedValue({
      inserted: 1,
      skipped: 0,
      updated: 0,
      deleted: 0
    });
    membersApi.fetchSettingsMembers.mockResolvedValue([
      { id: 'user-1', account: 'member', name: 'Member One' }
    ]);
    billingApi.listSettingsCreditAccounts.mockResolvedValue([
      {
        id: 'account-1',
        workspace_id: 'workspace-1',
        user_id: 'user-1',
        credit_unit: 'USD',
        charge_enabled: true,
        current_balance: '5.000000000000000000',
        reserved_amount: '1.000000000000000000',
        available_balance: '4.000000000000000000',
        credit_insufficient: false,
        revision: 1,
        created_at: '2026-08-17T00:00:00Z',
        updated_at: '2026-08-17T00:00:00Z'
      }
    ]);
    billingApi.listSettingsCreditLedger.mockResolvedValue([]);
    billingApi.executeSettingsCreditCommand.mockResolvedValue({});
  });

  test('AC5 displays all four default rates even with conditional overrides', async () => {
    const page = await billingApi.listSettingsPricingRules();
    billingApi.listSettingsPricingRules.mockResolvedValue({
      ...page,
      items: page.items.map((row) => ({
        ...row,
        rules: [
          {
            when: { input_tokens: { operator: 'gt' as const, value: 200000 } },
            overrides: { input_token_unit_price: '10' }
          }
        ]
      }))
    });
    await renderWithProviders(<PricingRulesPanel canManage />);
    expect(await screen.findByText('gpt-test')).toBeInTheDocument();
    for (const rate of [
      '1K / 0$',
      '1M / 5.00$',
      '1B / 0.000001$',
      '1M / 12.50$'
    ]) {
      expect(screen.getByText(rate)).toBeInTheDocument();
    }
  });

  test('weekday projection keeps sparse Monday-first order and resolves the current locale per render', async () => {
    const page = await billingApi.listSettingsPricingRules();
    billingApi.listSettingsPricingRules.mockResolvedValue({
      ...page,
      items: [{ ...page.items[0]!, weekday_mask: 0b100_0101 }]
    });
    try {
      // Same loaded module, real field-visibility control, three rendered states.
      // A module-hoisted Intl instance would retain its original locale.
      for (const [locale, expected] of [
        ['zh_Hans', '周一, 周三, 周日'],
        ['en_US', 'Mon, Wed, Sun'],
        ['zh_Hans', '周一, 周三, 周日']
      ] as const) {
        window.localStorage.setItem('1flowbase.ui.locale_preference', locale);
        await act(async () => { await appI18n.changeLanguage(locale); });
        const view = await renderWithProviders(<PricingRulesPanel canManage />);
        try {
          await screen.findByText('gpt-test');
          fireEvent.click(screen.getByRole('button', {
            name: appI18n.t('auto.field_configuration', { ns: 'sharedUi' })
          }));
          const panel = await screen.findByRole('dialog', {
            name: appI18n.t('table.customize', { ns: 'sharedUi' })
          });
          const checkbox = within(panel).getByRole('checkbox', {
            name: appI18n.t('auto.billing_weekday_mask', { ns: 'settings' })
          });
          if (!checkbox.matches(':checked')) fireEvent.click(checkbox);
          fireEvent.keyDown(panel, { key: 'Escape' });
          expect(await screen.findByText(expected)).toBeInTheDocument();
          if (locale === 'zh_Hans') {
            await act(async () => { await appI18n.changeLanguage('en_US'); });
            expect(await screen.findByRole('columnheader', { name: /Provider code/ })).toBeVisible();
          }
        } finally {
          view.unmount();
        }
      }
    } finally {
      window.localStorage.setItem('1flowbase.ui.locale_preference', 'zh_Hans');
      await act(async () => { await appI18n.changeLanguage('zh_Hans'); });
    }
  });

  test('AC5 edits and saves cache-write defaults and sparse rules without losing fields', async () => {
    const page = await billingApi.listSettingsPricingRules();
    const rules = [
      {
        when: { cache_write_ttl_seconds: 300 },
        overrides: { cache_write_token_unit_price: '15' }
      }
    ];
    billingApi.listSettingsPricingRules.mockResolvedValue({
      ...page,
      items: [{ ...page.items[0]!, rules }]
    });
    await renderWithProviders(<PricingRulesPanel canManage />);
    await screen.findByText('gpt-test');
    fireEvent.click(screen.getByRole('button', { name: /编\s*辑/ }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByLabelText('条件计费规则')).toHaveValue(
      JSON.stringify(rules, null, 2)
    );
    fireEvent.change(within(dialog).getByLabelText('缓存写入单价'), {
      target: { value: '13.25' }
    });
    const editedRules = [
      ...rules,
      {
        when: { input_tokens: { operator: 'gte', value: 200000 } },
        overrides: { output_token_unit_price: '60' }
      }
    ];
    fireEvent.change(within(dialog).getByLabelText('条件计费规则'), {
      target: { value: JSON.stringify(editedRules) }
    });
    fireEvent.click(
      within(dialog).getByRole('button', { name: /^(?:OK|确 定)$/ })
    );
    await waitFor(() =>
      expect(billingApi.updateSettingsPricingRule).toHaveBeenCalledWith(
        'rule-1',
        expect.objectContaining({
          cache_write_token_unit_price: '13.25',
          cache_write_token_unit_size: 1000000,
          rules: editedRules
        }),
        'csrf-123'
      )
    );
    const payload = billingApi.updateSettingsPricingRule.mock.calls[0]![1];
    expect(payload).not.toHaveProperty('rating_policy');
    expect(payload).not.toHaveProperty('rating_policy_enabled');
  });

  test.each(['{}', 'null', '{broken'])(
    'AC5 rejects non-array or malformed rules: %s',
    async (value) => {
      await renderWithProviders(<PricingRulesPanel canManage />);
      await screen.findByText('gpt-test');
      fireEvent.click(screen.getByRole('button', { name: /编\s*辑/ }));
      const dialog = await screen.findByRole('dialog');
      fireEvent.change(within(dialog).getByLabelText('条件计费规则'), {
        target: { value }
      });
      fireEvent.click(
        within(dialog).getByRole('button', { name: /^(?:OK|确 定)$/ })
      );
      expect(
        await within(dialog).findByText('请输入有效的 JSON 数组')
      ).toBeInTheDocument();
      expect(billingApi.updateSettingsPricingRule).not.toHaveBeenCalled();
    }
  );

  test('opens installed pricing read-only without requesting the remote catalog', async () => {
    await renderWithProviders(<PricingRulesPanel />);
    fireEvent.click(await screen.findByRole('button', { name: 'gpt-test' }));
    const drawer = within(await screen.findByRole('dialog'));
    const table = within(drawer.getByRole('table', { name: '价格对比' }));
    expect(table.getAllByRole('columnheader')).toHaveLength(5);
    expect(table.getAllByRole('rowheader')).toHaveLength(1);
    expect(table.getByText('$12.50')).toBeVisible();
    expect(table.queryByText('最低')).not.toBeInTheDocument();
    expect(drawer.queryByText('价格走势')).not.toBeInTheDocument();
    expect(billingApi.getSettingsPricingCatalog).not.toHaveBeenCalled();
  });

  test('shows fixed pricing columns and opens the validated rule editor', async () => {
    await renderWithProviders(<PricingRulesPanel canManage />);
    expect(await screen.findByText('gpt-test')).toBeInTheDocument();
    expect(screen.getByText('1K / 0$')).toBeInTheDocument();
    expect(screen.getByText('1M / 5.00$')).toBeInTheDocument();
    expect(screen.getByText('1B / 0.000001$')).toBeInTheDocument();
    expect(
      screen.getByRole('columnheader', { name: '生效时间' })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('columnheader', { name: '失效时间' })
    ).toBeInTheDocument();
    expect(screen.getByText('永久有效')).toBeInTheDocument();
    expect(
      screen.queryByRole('columnheader', { name: '时区' })
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '字段配置' }));
    const columnOptions = await screen.findByRole('dialog', {
      name: '自定义显示字段'
    });
    for (const name of ['时区', '适用星期', '时段开始', '时段结束', '优先级']) {
      expect(
        within(columnOptions).getByRole('checkbox', { name })
      ).toBeInTheDocument();
    }
    for (const name of ['适用星期', '时段开始', '时段结束']) {
      fireEvent.click(within(columnOptions).getByRole('checkbox', { name }));
    }
    expect(await screen.findByText('每天')).toBeInTheDocument();
    expect(screen.getAllByText('不限')).toHaveLength(2);

    fireEvent.keyDown(within(columnOptions).getByRole('textbox'), {
      key: 'Escape'
    });
    expect(screen.getByRole('button', { name: '字段配置' })).toHaveAttribute(
      'aria-expanded',
      'false'
    );
    fireEvent.click(screen.getByRole('button', { name: /新增计费规则/ }));
    const editor = await screen.findByRole('dialog', { name: '新增计费规则' });
    expect(
      within(editor).getByLabelText('输入 Token 单位')
    ).toBeInTheDocument();
    expect(within(editor).getByLabelText('缓存命中单价')).toBeInTheDocument();
    expect(within(editor).getByLabelText('缓存写入单价')).toBeInTheDocument();
    expect(within(editor).getByLabelText('条件计费规则')).toHaveValue('[]');
    expect(within(editor).getByLabelText('条件计费规则')).toBeEnabled();
  });

  test('submits pricing filters through the shared server-paginated table', async () => {
    await renderWithProviders(<PricingRulesPanel canManage />);
    await screen.findByText('gpt-test');
    fireEvent.change(screen.getByLabelText('上游模型 ID'), {
      target: { value: 'gpt-5' }
    });
    fireEvent.click(screen.getByRole('button', { name: /筛\s*选/ }));
    await waitFor(() =>
      expect(billingApi.listSettingsPricingRules).toHaveBeenLastCalledWith(
        expect.objectContaining({
          upstream_model_id: 'gpt-5',
          page: 1,
          page_size: 20
        })
      )
    );
    const list = billingApi.listSettingsPricingRules;
    const previous = list.mock.calls.at(-1)?.[0];
    const calls = list.mock.calls.length;
    const refresh = screen.getByRole('button', { name: /刷\s*新/ });
    await waitFor(() => expect(refresh).not.toHaveClass('ant-btn-loading'));
    fireEvent.click(refresh);
    await waitFor(() => expect(list).toHaveBeenCalledTimes(calls + 1));
    expect(list).toHaveBeenLastCalledWith(previous);
  });

  test.each([
    [[], false, false],
    [['billing.pricing_catalog.import'], true, false],
    [['billing.pricing_catalog.sync'], false, true]
  ])('pricing catalog isolates import and sync grants %j', async (permissions, canImport, canSync) => {
    const state = useAuthStore.getState();
    useAuthStore.setState({ actor: { ...state.actor!, effective_display_role: 'readonly.audit.20261102' }, me: { ...state.me!, effective_display_role: 'readonly.audit.20261102', policy_fingerprint: 'fixture-policy' } });
    seedAccessFixture(permissions as string[]);
    await renderWithProviders(<PricingCatalogPanel />);
    await screen.findByText('zero');
    if (canImport) expect(screen.getByRole('button', { name: /安装已加载/ })).toBeEnabled();
    else expect(screen.getByRole('button', { name: /安装已加载/ })).toBeDisabled();
    if (canSync) expect(screen.getByRole('button', { name: /同\s*步/ })).toBeEnabled();
    else expect(screen.getByRole('button', { name: /同\s*步/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /刷新远程目录/ })).toBeEnabled();
    expect(billingApi.importSettingsPricingCatalog).not.toHaveBeenCalled();
    expect(billingApi.pricingSyncJob).not.toHaveBeenCalled();
  });

  test('loads, refreshes, and installs the remote official catalog without update semantics', async () => {
    await renderWithProviders(<PricingCatalogPanel />);
    expect(await screen.findByText('zero')).toBeInTheDocument();
    expect(
      screen.getByText('缓存写入单价')
    ).toBeInTheDocument();
    expect(screen.getAllByText('1M / 0$')).toHaveLength(3);
    expect(screen.getByText('1M / 12.50$')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /刷新远程目录/ }));
    await waitFor(() =>
      expect(billingApi.getSettingsPricingCatalog).toHaveBeenCalledTimes(2)
    );
    fireEvent.click(screen.getByRole('button', { name: /安装已加载/ }));
    await waitFor(() =>
      expect(billingApi.importSettingsPricingCatalog).toHaveBeenCalledWith(
        ['10000000-0000-4000-8000-000000000001'],
        'csrf-123'
      )
    );
    expect(await screen.findByText('目录安装完成')).toBeInTheDocument();
    expect(screen.getByText('已安装: 1; 已跳过: 0')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('厂家 Code'), {
      target: { value: 'openai' }
    });
    fireEvent.change(screen.getByLabelText('上游模型 ID'), {
      target: { value: 'gpt' }
    });
    fireEvent.click(screen.getByRole('button', { name: /筛\s*选/ }));
    await waitFor(() =>
      expect(billingApi.getSettingsPricingCatalog).toHaveBeenLastCalledWith({
        provider_code: 'openai',
        upstream_model_id: 'gpt',
        page: 1,
        page_size: 20
      })
    );
  });

  test('loads totals with rows and retains the successful page through paging and refresh failures', async () => {
    const first = await billingApi.getSettingsPricingCatalog();
    let rejectNext: ((error: Error) => void) | undefined;
    billingApi.getSettingsPricingCatalog.mockReset().mockImplementation((filter) => {
      if (filter.page === 2) return new Promise((_resolve, reject) => { rejectNext = reject; });
      return Promise.resolve({ ...first, total_count: 41 });
    });
    await renderWithProviders(<PricingCatalogPanel />);
    expect(await screen.findByText('zero')).toBeInTheDocument();
    expect(screen.getByText('已加载 1 / 41 个模型')).toBeInTheDocument();
    expect(billingApi.getSettingsPricingCatalog.mock.calls).toEqual([[{ page: 1, page_size: 20 }]]);
    fireEvent.click(screen.getByRole('button', { name: /加载更多/ }));
    await waitFor(() =>
      expect(billingApi.getSettingsPricingCatalog).toHaveBeenLastCalledWith({
        page: 2,
        page_size: 20
      })
    );
    expect(screen.getByText('zero')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /安装已加载/ })).toBeDisabled();
    rejectNext!(new Error('page unavailable'));
    expect(await screen.findByText('加载失败，已保留加载的模型。')).toBeInTheDocument();
    expect(screen.getByText('zero')).toBeInTheDocument();
    expect(screen.getByText('已加载 1 / 41 个模型')).toBeInTheDocument();
    billingApi.getSettingsPricingCatalog.mockRejectedValue(new Error('offline'));
    fireEvent.click(screen.getByRole('button', { name: /刷新远程目录/ }));
    await waitFor(() => expect(screen.getByRole('button', { name: /刷新远程目录/ })).not.toHaveClass('ant-btn-loading'));
    expect(screen.getByText('zero')).toBeInTheDocument();
    expect(screen.getByText('已加载 1 / 41 个模型')).toBeInTheDocument();
    billingApi.getSettingsPricingCatalog.mockImplementation((filter) => Promise.resolve({
      ...first, page: filter.page ?? 1, total_count: 41,
      items: [{ ...first.items[0], id: 'second', upstream_model_id: 'refreshed-model' }]
    }));
    fireEvent.click(screen.getByRole('button', { name: /刷新远程目录/ }));
    expect(await screen.findByText('refreshed-model')).toBeInTheDocument();
    expect(screen.queryByText('any')).not.toBeInTheDocument();
  });

  test('retries just the failed batch, retaining the first cards and installing their combined IDs', async () => {
    const first = await billingApi.getSettingsPricingCatalog();
    const initial = { ...first, total_count: 21 };
    billingApi.getSettingsPricingCatalog.mockReset()
      .mockResolvedValueOnce(initial)
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValueOnce({ ...initial, page: 2, items: [{ ...first.items[0], id: 'second', upstream_model_id: 'second-model' }] });
    await renderWithProviders(<PricingCatalogPanel />);
    fireEvent.click(await screen.findByRole('button', { name: /加载更多/ }));
    fireEvent.click(await screen.findByRole('button', { name: /重\s*试/ }));
    expect(await screen.findByText('second-model')).toBeVisible();
    expect(screen.getByText('any')).toBeVisible();
    expect(billingApi.getSettingsPricingCatalog.mock.calls.map(([args]) => args.page)).toEqual([1, 2, 2]);
    fireEvent.click(screen.getByRole('button', { name: /安装已加载/ }));
    await waitFor(() => expect(billingApi.importSettingsPricingCatalog).toHaveBeenCalledWith([first.items[0].id, 'second'], 'csrf-123'));
  });

  test('refreshes only page one and replaces previous batches only after success', async () => {
    const first = await billingApi.getSettingsPricingCatalog();
    const initial = { ...first, total_count: 21 };
    billingApi.getSettingsPricingCatalog.mockReset()
      .mockResolvedValueOnce(initial)
      .mockResolvedValueOnce({ ...initial, page: 2, items: [{ ...first.items[0], id: 'second', upstream_model_id: 'second-model' }] })
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValueOnce({ ...initial, catalog_version: 'new' });
    await renderWithProviders(<PricingCatalogPanel />);
    fireEvent.click(await screen.findByRole('button', { name: /加载更多/ }));
    expect(await screen.findByText('second-model')).toBeVisible();
    const refresh = screen.getByRole('button', { name: /刷新远程目录/ });
    fireEvent.click(refresh);
    expect(await screen.findByText('加载失败，已保留加载的模型。')).toBeVisible();
    expect(screen.getByText('second-model')).toBeVisible();
    fireEvent.click(refresh);
    await waitFor(() => expect(screen.queryByText('second-model')).not.toBeInTheDocument());
    expect(billingApi.getSettingsPricingCatalog.mock.calls.map(([args]) => args.page)).toEqual([1, 2, 1, 1]);
  });

  test('never appends a different catalog version to the loaded models', async () => {
    const first = await billingApi.getSettingsPricingCatalog();
    billingApi.getSettingsPricingCatalog.mockImplementation(async (filter) => ({
      ...first, total_count: 23, page: filter.page ?? 1,
      catalog_version: filter.page === 2 ? 'new' : 'old',
      items: filter.page === 2 ? [{ ...first.items[0], id: 'second', upstream_model_id: 'should-not-append' }] : first.items
    }));
    await renderWithProviders(<PricingCatalogPanel />);
    fireEvent.click(await screen.findByRole('button', { name: /加载更多/ }));
    expect(await screen.findByText('远程目录已更新，请刷新后继续。')).toBeVisible();
    expect(screen.queryByText('should-not-append')).not.toBeInTheDocument();
    expect(screen.getByText('any')).toBeVisible();
  });

  test('shows version and conditional prices without fetching again for detail', async () => {
    const first = await billingApi.getSettingsPricingCatalog();
    billingApi.getSettingsPricingCatalog.mockResolvedValue({ ...first, items: [{
      ...first.items[0], upstream_model_id: 'deepseek-flash',
      extensions: { upstream_model: { name: 'DeepSeek V4.1 Flash 1214', canonical_model_id: 'deepseek/deepseek-v4.1-flash-1214' } },
      rules: [['01:00:00', '04:00:00'], ['06:00:00', '10:00:00']].map(([local_time_start, local_time_end]) => ({
        when: { timezone: 'UTC', local_time_start, local_time_end },
        overrides: { input_token_unit_price: '0.3' }
      }))
    }] });
    await renderWithProviders(<PricingCatalogPanel />);
    const title = await screen.findByText('DeepSeek V4.1 Flash 1214');
    expect(screen.getByText('deepseek-flash')).toBeVisible();
    const requests = billingApi.getSettingsPricingCatalog.mock.calls.length;
    fireEvent.click(title);
    const drawer = within(await screen.findByRole('dialog'));
    expect(drawer.getByRole('separator', { name: '调整详情宽度' })).toBeInTheDocument();
    const comparison = drawer.getByRole('table', { name: '价格对比' });
    expect(within(comparison).getByText('$12.50')).toBeVisible();
    expect(within(comparison).getAllByRole('columnheader').slice(1).map(th => th.childNodes[0]?.textContent)).toEqual([
      '输入价格', '输出价格', '缓存命中价格', '缓存写入单价'
    ]);
    expect(within(comparison).getAllByRole('rowheader').map(th => th.textContent)).toEqual([
      '基础价格', '最低', '最高', '涨幅'
    ]);
    const trend = drawer.getByRole('heading', { name: '价格走势' });
    expect(comparison).toAppearBefore(trend);
    expect(trend).toBeVisible();
    fireEvent.click(drawer.getByText('7 天'));
    const slider = drawer.getByRole('slider', { name: '时段' });
    expect(slider).toBeVisible();
    const prices = ['1', '2'].map((value) => {
      fireEvent.change(slider, { target: { value } });
      expect(slider).toHaveValue(value);
      return slider.getAttribute('aria-valuetext')?.split(' ').at(-1);
    });
    expect(prices.sort()).toEqual(['$0', '$0.30']);
    expect(drawer.getAllByText('$0.30').length).toBeGreaterThan(0);
    expect(drawer.queryByText('目录版本')).not.toBeInTheDocument();
    fireEvent.click(drawer.getByText(/计费规则/));
    expect(drawer.getByText(/01:00.*04:00/)).toBeVisible();
    expect(drawer.getByText(/06:00.*10:00/)).toBeVisible();
    expect(drawer.getAllByText('$0.30')).toHaveLength(2);
    fireEvent.click(drawer.getByText('模型信息'));
    expect(drawer.getByText('deepseek/deepseek-v4.1-flash-1214')).toBeVisible();
    expect(drawer.getByText('2026-08-17 00:00:00 UTC')).toBeVisible();
    expect(billingApi.getSettingsPricingCatalog).toHaveBeenCalledTimes(requests);
  });

  test('does not present an unavailable first page as an empty catalog', async () => {
    billingApi.getSettingsPricingCatalog.mockReset().mockRejectedValue(new Error('page offline'));
    await renderWithProviders(<PricingCatalogPanel />);
    await waitFor(() => expect(screen.getAllByText('远程计费目录暂时不可用').length).toBeGreaterThan(0));
    expect(screen.queryByText(/当前内置目录没有可导入规则/)).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /安装已加载/ })).toBeDisabled();
  });

  test('AC-001 submits and reports success when crypto.randomUUID is unavailable', async () => {
    const descriptor = Object.getOwnPropertyDescriptor(crypto, 'randomUUID');
    Object.defineProperty(crypto, 'randomUUID', {
      configurable: true,
      value: undefined
    });

    try {
      await renderWithProviders(<CreditManagementPanel canManage />);
      expect(await screen.findByText('$4.00')).toBeInTheDocument();
      fireEvent.click(screen.getByRole('button', { name: '增加额度' }));
      const dialog = await screen.findByRole('dialog');
      const amount = within(dialog).getByLabelText('金额（USD）');
      fireEvent.change(amount, { target: { value: '2.50' } });
      fireEvent.change(within(dialog).getByLabelText('原因'), {
        target: { value: 'test grant' }
      });
      fireEvent.click(screen.getByRole('button', { name: /^(?:OK|确 定)$/ }));
      await waitFor(() =>
        expect(billingApi.executeSettingsCreditCommand).toHaveBeenCalledWith(
          'user-1',
          'grant',
          expect.objectContaining({
            amount: '2.50',
            idempotency_key: expect.stringMatching(
              /^console:grant:user-1:[0-9a-f-]{36}$/
            )
          }),
          'csrf-123'
        )
      );
      expect(await screen.findByText('额度操作已完成')).toBeInTheDocument();
    } finally {
      if (descriptor) {
        Object.defineProperty(crypto, 'randomUUID', descriptor);
      }
    }
  });

  test('AC-002 keeps the form open and reports a failed credit command', async () => {
    billingApi.executeSettingsCreditCommand.mockRejectedValueOnce(
      new Error('backend rejected')
    );
    await renderWithProviders(<CreditManagementPanel canManage />);
    expect(await screen.findByText('$4.00')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '调整余额' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.change(within(dialog).getByLabelText('金额（USD）'), {
      target: { value: '9.75' }
    });
    fireEvent.click(screen.getByRole('button', { name: /^(?:OK|确 定)$/ }));

    expect(await screen.findByText('额度操作失败，请重试')).toBeInTheDocument();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(within(dialog).getByLabelText('金额（USD）')).toHaveValue('9.75');
  });

  test('shows server progress, retries in one dialog and cancels the running job', async () => {
    authenticate();
    const running = { job_id: 'id', phase: 'downloading', completed_pages: 2, total_pages: 4, downloaded: 36, unchanged: 5,
      retry: { document: 'pages/128.json', attempt: 2, max_retries: 3, retry_after_ms: 2000, reason: 'timeout' } };
    billingApi.pricingSyncJob.mockImplementation(async (_csrf, action) => action === 'cancel' ? { ...running, phase: 'cancelled', retry: null } : running);
    await renderWithProviders(<PricingCatalogPanel />);
    fireEvent.click(await screen.findByRole('button', { name: /^同\s*步$/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText(/pages\/128.json/)).toBeInTheDocument();
    expect(dialog.getByText(/2 \/ 4/)).toBeInTheDocument();
    fireEvent.click(dialog.getByRole('button', { name: '取消同步' }));
    expect(await dialog.findByText('同步已取消')).toBeInTheDocument();
    expect(billingApi.pricingSyncJob).toHaveBeenCalledWith('csrf-123', 'cancel', 'id');
  });

  test('an immediately completed restart supersedes the cached failure for the same job', async () => {
    billingApi.pricingSyncJob
      .mockResolvedValueOnce({ job_id: 'restart', phase: 'index' })
      .mockResolvedValueOnce({ job_id: 'restart', phase: 'failed', error: 'invalid' })
      .mockResolvedValueOnce({
        job_id: 'restart', phase: 'completed',
        summary: { inserted: 1, updated: 0, unchanged: 0, retired: 0 }
      });
    await renderWithProviders(<PricingCatalogPanel />);
    fireEvent.click(await screen.findByRole('button', { name: /^同\s*步$/ }));
    fireEvent.click(await screen.findByRole('button', { name: '重新同步' }, { timeout: 3000 }));
    expect(await screen.findByText('模型价格同步完成')).toBeVisible();
    expect(billingApi.pricingSyncJob.mock.calls.map(([, action]) => action)).toEqual([
      'start', 'status', 'start'
    ]);
  });

  test('polls a manual job and reports the committed result', async () => {
    authenticate();
    billingApi.pricingSyncJob.mockResolvedValueOnce({job_id:'id',phase:'index'}).mockResolvedValue({
      job_id:'id',phase:'completed',summary:{inserted:2,updated:20,unchanged:1,retired:0}
    });
    await renderWithProviders(<PricingCatalogPanel />);
    fireEvent.click(await screen.findByRole('button', { name: /^同\s*步$/ }));
    expect(await screen.findByText('模型价格同步完成', {}, { timeout: 3000 })).toBeInTheDocument();
    expect(screen.getByText('新增: 2；更新: 20；未变化: 1；停用重复项: 0')).toBeInTheDocument();
    expect(billingApi.pricingSyncJob).toHaveBeenCalledWith('csrf-123','status','id');
  });
  test('credit users are queried without passing the React Query context as a department filter', async () => {
    await renderWithProviders(<CreditManagementPanel canManage={false} />);
    await screen.findByText('Member One');
    expect(membersApi.fetchSettingsMembers).toHaveBeenCalledWith();
  });
});
