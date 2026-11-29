import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { beforeEach, expect, test, vi } from 'vitest';

import {
  fetchSettingsHostInfrastructureMemoryEntries,
  fetchSettingsHostInfrastructureMemoryOverview,
  fetchSettingsHostInfrastructureMemoryStatsOverview,
  fetchSettingsHostInfrastructureMemoryTree,
  type SettingsHostInfrastructureMemoryContract,
  type SettingsHostInfrastructureMemoryTree
} from '../../../api/host-infrastructure';
import { HostInfrastructureMemoryObservationPanel } from '../HostInfrastructureMemoryObservationPanel';

vi.mock(import('../../../api/host-infrastructure'), async (importOriginal) => ({
  ...(await importOriginal()),
  fetchSettingsHostInfrastructureMemoryEntries: vi.fn(),
  fetchSettingsHostInfrastructureMemoryOverview: vi.fn(),
  fetchSettingsHostInfrastructureMemoryStatsOverview: vi.fn(),
  fetchSettingsHostInfrastructureMemoryTree: vi.fn()
}));

type Contract = 'A' | 'B';
const contracts: Record<Contract, SettingsHostInfrastructureMemoryContract> = {
  A: contract('A'),
  B: contract('B')
};
const fetchEntries = vi.mocked(fetchSettingsHostInfrastructureMemoryEntries);
const fetchTree = vi.mocked(fetchSettingsHostInfrastructureMemoryTree);
const page = {
  next_cursor: null,
  limit: 50,
  byte_limit: 65536,
  emitted_bytes: 0,
  truncated_by_byte_limit: false
};

function contract(code: Contract): SettingsHostInfrastructureMemoryContract {
  return {
    contract_code: code,
    label: `Contract ${code}`,
    provider_code: 'local',
    supported: true,
    capabilities: {
      list_entries: true,
      list_tree: true,
      search_entries: true,
      reveal_value: false,
      default_page_size: 50,
      max_page_size: 50,
      default_byte_limit: 65536,
      max_byte_limit: 65536,
      default_preview_size_bytes: 1024,
      max_full_value_size_bytes: 65536,
      max_value_size_bytes: 65536,
      max_payload_size_bytes: 65536
    }
  };
}

function treeResponse(
  code: Contract,
  path: string[],
  childLabel = `${code} current child`
): SettingsHostInfrastructureMemoryTree {
  return {
    ...contracts[code],
    ...page,
    inspection_path: path,
    nodes: path.length
      ? [
          {
            node_ref: 'child',
            label: childLabel,
            inspection_path: [...path, 'child'],
            depth: 2,
            has_children: false
          }
        ]
      : [
          {
            // node_ref is unique within a contract, not across contracts.
            node_ref: 'root',
            label: `${code} root`,
            inspection_path: [code],
            depth: 1,
            has_children: true
          }
        ]
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(fetchSettingsHostInfrastructureMemoryOverview).mockResolvedValue({
    can_manage: false,
    contracts: [contracts.A, contracts.B]
  });
  vi.mocked(
    fetchSettingsHostInfrastructureMemoryStatsOverview
  ).mockResolvedValue({
    inspection_path: [],
    contracts: [],
    entry_count: 0,
    sensitive_entry_count: 0,
    total_value_size_bytes: 0
  });
  fetchEntries.mockImplementation(async (code, request) => ({
    ...contracts[code as Contract],
    ...page,
    inspection_path: request?.inspection_path ?? [],
    entries: []
  }));
  fetchTree.mockImplementation(async (code, request) =>
    treeResponse(code as Contract, request?.inspection_path ?? [])
  );
});

function renderPanel() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } }
  });
  render(
    <QueryClientProvider client={queryClient}>
      <HostInfrastructureMemoryObservationPanel canManage={false} />
    </QueryClientProvider>
  );
}

async function openContract(code: Contract) {
  fireEvent.click(await screen.findByRole('tab', { name: `Contract ${code}` }));
  return screen.findByText(`${code} root`);
}

test('switching contracts never queries B with the selected A inspection', async () => {
  renderPanel();
  fireEvent.click(await openContract('A'));
  await waitFor(() =>
    expect(fetchEntries).toHaveBeenCalledWith('A', {
      inspection_path: ['A'],
      cursor: null,
      limit: 50
    })
  );

  const bRoot = await openContract('B');
  expect(fetchEntries.mock.calls.filter(([code]) => code === 'B')).toEqual([]);

  fireEvent.click(bRoot);
  await waitFor(() =>
    expect(fetchEntries).toHaveBeenCalledWith('B', {
      inspection_path: ['B'],
      cursor: null,
      limit: 50
    })
  );
});

test.each(['B', 'A'] as const)(
  'a late A expansion cannot attach children to the active %s inspection after switching',
  async (target) => {
    let finishA!: (value: SettingsHostInfrastructureMemoryTree) => void;
    const pendingA = new Promise<SettingsHostInfrastructureMemoryTree>(
      (resolve) => {
        finishA = resolve;
      }
    );
    fetchTree
      .mockImplementationOnce(async (code, request) =>
        treeResponse(code as Contract, request?.inspection_path ?? [])
      )
      .mockReturnValueOnce(pendingA);

    renderPanel();
    await openContract('A');
    fireEvent.click(screen.getByTestId('host-memory-panel-tree-switcher'));
    await waitFor(() =>
      expect(fetchTree).toHaveBeenCalledWith('A', {
        inspection_path: ['A'],
        limit: 50
      })
    );

    await openContract('B');
    if (target === 'A') await openContract('A');
    await act(async () => finishA(treeResponse('A', ['A'], 'Late A child')));

    // Search opens a parent of every matching loaded child; it issues no child request.
    const tree = within(screen.getByTestId('host-memory-panel-tree'));
    const search = tree.getByRole('searchbox');
    fireEvent.change(search, { target: { value: 'Late A child' } });
    expect(tree.queryByText('Late A child')).not.toBeInTheDocument();

    fireEvent.change(search, { target: { value: '' } });
    fireEvent.click(tree.getByTestId('host-memory-panel-tree-switcher'));
    expect(
      await tree.findByText(`${target} current child`)
    ).toBeInTheDocument();
  }
);
