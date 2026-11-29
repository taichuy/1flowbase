import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

const apiClientMocks = vi.hoisted(() => ({
  revalidateBlockNodeCode: vi.fn()
}));

const nativeRuntime = vi.hoisted(() => ({
  evaluate: vi.fn(async (artifact: unknown, _registry?: unknown) => ({
    ok: true as const,
    artifact,
    component: () => null,
    diagnostics: [] as []
  }))
}));

vi.mock('@1flowbase/api-client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@1flowbase/api-client')>();
  return {
    ...actual,
    revalidateConsoleFrontstageBlockNodeCode:
      apiClientMocks.revalidateBlockNodeCode
  };
});

vi.mock('../../lib/native-modules/modal/evaluator', () => ({
  evaluateFrontstageReactArtifact: nativeRuntime.evaluate
}));

import type {
  NativeReactComponentArtifact,
  NativeReactModuleRegistry,
  NativeReactResolvedModuleAsset
} from '@1flowbase/page-runtime';
import type { ConsoleFrontstageBlockNodeCode } from '@1flowbase/api-client';

import { useFrontstagePageCanvasNativePreparations } from '../../hooks/use-frontstage-page-canvas-native-preparations';
import { normalizeFrontstageBlockCatalog } from '../../lib/block-catalog';
import type { FrontstagePageCanvasBlockCodeReadPlan } from '../../lib/page-canvas/runtime-source';

const SOURCE = 'export default function Block() { return null; }';

function fetchedCatalog(source: string) {
  return normalizeFrontstageBlockCatalog([{
    installation_id: 'fixture-installation',
    provider_code: 'fixture',
    plugin_id: 'fixture.blocks',
    plugin_version: '1.0.0',
    contribution_code: 'probe',
    title: 'Probe',
    runtime: 'native_react',
    entry: 'probe.tsx',
    isolated_entry_asset: null,
    code_modules: [{ source, version: '1.0.0', exports: ['default'], binding: 'fetched', assets: [{ path: 'module.js', sha256: 'a'.repeat(64), role: 'browser_module', media_type: 'text/javascript; charset=utf-8' }] }],
    context_contract: { primitives: [], input_schema: { type: 'object' } },
    permissions: { network: 'none', storage: 'none', secrets: 'none' },
    ui_capabilities: [],
    frontend_contribution_id: 'frontend-block.fixture-installation.probe',
    frontend_block_id: 'fixture-installation:probe',
    frontend_block_version: '1.0.0',
    runtime_kind: 'trusted_native',
    execution_kind: 'ui_mount',
    isolation_requirement: 'trusted_host_realm',
    requested_permissions: ['frontend-block.ui-mount.trusted-host'],
    granted_permissions: ['frontend-block.ui-mount.trusted-host'],
    workspace_id: 'workspace-1',
    lifecycle_kind: 'workspace_assignment',
    graph_fingerprint: 'fixture-graph',
    provenance: { module_id: '1flowbase.boot.core', module_version: '1', module_kind: 'boot_core' },
    disable_reason: null
  }]).items;
}

describe('useFrontstagePageCanvasNativePreparations', () => {
  beforeEach(() => nativeRuntime.evaluate.mockClear());

  test('I2005-AC-001 prepares a block without re-rendering its page owner', async () => {
    const ownerRender = vi.fn();
    const plan = readPlan();
    const artifact = createArtifact();
    const fetchSource = vi.fn(async () => ({
      block_id: 'block-1',
      page_id: 'page-1',
      source_code: SOURCE,
      source_sha256: null
    }));
    const artifactCache = {
      get: vi.fn(async (_identity: { module_policy_sha256: string }) => ({
        status: 'hit' as const,
        artifact,
        tier: 'l1' as const
      })),
      put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
    };
    const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
      definitions: [],
      load: vi.fn(async () => ({})),
      resolveModuleMap: vi.fn(async () => ({})),
      resolveModuleAssets: vi.fn(async () => [])
    });
    const { result } = renderHook(() => {
      ownerRender();
      return useFrontstagePageCanvasNativePreparations({
        actorId: 'actor-1',
        actorWorkspaceId: 'workspace-1',
        readPlan: plan,
        fetchSource,
        artifactCache,
        moduleRegistryFactory
      });
    });
    await waitFor(() =>
      expect(
        result.current.preparations.getBlockSnapshot('block-1')
      ).toMatchObject({
        status: 'ready',
        prepared: { artifactCacheTier: 'l1' }
      })
    );
    expect(ownerRender).toHaveBeenCalledOnce();
  });

  test('AC-002 and AC-003 re-fetches and compiles only the refreshed block without reading its artifact cache', async () => {
    const artifact = createArtifact();
    const fetchSource = vi.fn(
      async (): Promise<ConsoleFrontstageBlockNodeCode> => ({
        block_id: 'block-1',
        page_id: 'page-1',
        source_code: SOURCE,
        source_sha256: null
      })
    );
    const compile = vi.fn(async (_input: unknown) => ({
      ok: true as const,
      artifact,
      diagnostics: [] as []
    }));
    const artifactCache = {
      get: vi.fn(async (_identity: { module_policy_sha256: string }) => ({
        status: 'hit' as const,
        artifact
      })),
      put: vi.fn(async () => new Promise<never>(() => {}))
    };
    const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
      definitions: [],
      load: vi.fn(async () => ({})),
      resolveModuleMap: vi.fn(async () => ({})),
      resolveModuleAssets: vi.fn(async () => [])
    });
    const { result } = renderHook(() =>
      useFrontstagePageCanvasNativePreparations({
        actorId: 'actor-1',
        actorWorkspaceId: 'workspace-1',
        readPlan: readPlan(),
        fetchSource,
        compile,
        artifactCache,
        moduleRegistryFactory
      })
    );

    await waitFor(() =>
      expect(
        result.current.preparations.getBlockSnapshot('block-1')
      ).toMatchObject({ status: 'ready' })
    );
    expect(fetchSource).toHaveBeenCalledOnce();
    expect(compile).not.toHaveBeenCalled();
    expect(artifactCache.get).toHaveBeenCalledOnce();

    const before = result.current.preparations.getBlockSnapshot('block-1');
    await act(async () => { result.current.refreshBlock('block-1'); });

    await waitFor(() => expect(fetchSource).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(compile).toHaveBeenCalledOnce());
    expect(artifactCache.get).toHaveBeenCalledOnce();
    await waitFor(() =>
      expect(
        result.current.preparations.getBlockSnapshot('block-1')
      ).toMatchObject({
        status: 'ready',
        generation: 1
      })
    );
    expect(nativeRuntime.evaluate).toHaveBeenCalledTimes(2);
    expect(nativeRuntime.evaluate.mock.calls[1][1]).not.toBe(
      nativeRuntime.evaluate.mock.calls[0][1]
    );
    const refreshed = result.current.preparations.getBlockSnapshot('block-1');
    if (before?.status !== 'ready' || refreshed?.status !== 'ready')
      throw new Error('Expected ready components');
    expect(refreshed.prepared.component).not.toBe(before.prepared.component);
    expect(compile).toHaveBeenCalledWith(
      expect.objectContaining({ signal: expect.any(AbortSignal) })
    );
    expect(compile.mock.calls[0][0]).not.toHaveProperty('flightKey');
  });

  test.each(['host', 'catalog'])('%s module policy changes invalidate the ready preparation and artifact identity', async (policyOwner) => {
    const artifact = createArtifact();
    const plan = readPlan();
    if (policyOwner === 'catalog') {
      Object.assign(plan.requests[0], {
        installationId: 'fixture-installation',
        providerCode: 'fixture',
        pluginId: 'fixture.blocks',
        pluginVersion: '1.0.0',
        contributionCode: 'probe'
      });
    }
    const fetchSource = vi.fn(async () => ({
      block_id: 'block-1',
      page_id: 'page-1',
      source_code: SOURCE,
      source_sha256: null
    }));
    const artifactCache = {
      get: vi.fn(async (_identity: { module_policy_sha256: string }) => ({
        status: 'hit' as const,
        artifact
      })),
      put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
    };
    const factory =
      (moduleSource: string) => (): NativeReactModuleRegistry => ({
        definitions: [{ module_source: moduleSource, exports: ['default'] }],
        load: vi.fn(async () => ({})),
        resolveModuleMap: vi.fn(async () => ({})),
        resolveModuleAssets: vi.fn(async () => [])
      });
    const hostFactory = factory('host-policy');
    const policy = (moduleSource: string) => ({
      moduleRegistryFactory: policyOwner === 'host' ? factory(moduleSource) : hostFactory,
      catalogEntries: policyOwner === 'catalog' ? fetchedCatalog(moduleSource) : undefined
    });
    const { result, rerender } = renderHook(
      ({ moduleRegistryFactory, catalogEntries }) =>
        useFrontstagePageCanvasNativePreparations({
          actorId: 'actor-1',
          actorWorkspaceId: 'workspace-1',
          readPlan: plan,
          fetchSource,
          artifactCache,
          moduleRegistryFactory,
          catalogEntries
        }),
      { initialProps: policy('@fixture/first-policy') }
    );
    await waitFor(() =>
      expect(
        result.current.preparations.getBlockSnapshot('block-1')
      ).toMatchObject({ status: 'ready' })
    );
    const originalScheduler = result.current.preparations;
    expect(nativeRuntime.evaluate.mock.calls.at(-1)?.[1]).toMatchObject({
      definitions: expect.arrayContaining([expect.objectContaining({ module_source: '@fixture/first-policy' })])
    });
    rerender(policy('@fixture/second-policy'));
    expect(result.current.preparations).toBe(originalScheduler);
    await waitFor(() => expect(artifactCache.get).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(
        result.current.preparations.getBlockSnapshot('block-1')
      ).toMatchObject({ status: 'ready', generation: 1 })
    );
    expect(artifactCache.get.mock.calls[0][0].module_policy_sha256).not.toBe(
      artifactCache.get.mock.calls[1][0].module_policy_sha256
    );
    expect(nativeRuntime.evaluate).toHaveBeenCalledTimes(2);
    expect(nativeRuntime.evaluate.mock.calls.at(-1)?.[1]).toMatchObject({
      definitions: expect.arrayContaining([expect.objectContaining({ module_source: '@fixture/second-policy' })])
    });
  });

  test('actor and workspace switches discard scheduler, source copies and evaluated factories', async () => {
    const artifact = createArtifact();
    const basePlan = readPlan();
    const fetchSource = vi.fn(async (_request: unknown, _signal: AbortSignal, _cached?: unknown) => ({
      block_id: 'block-1', page_id: 'page-1', source_code: SOURCE, source_sha256: null
    }));
    const artifactCache = {
      get: vi.fn(async (_identity: { actorId: string; workspaceId: string }) => ({ status: 'hit' as const, artifact })),
      put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
    };
    const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
      definitions: [], load: vi.fn(async () => ({})), resolveModuleMap: vi.fn(async () => ({})), resolveModuleAssets: vi.fn(async () => [])
    });
    const { result, rerender } = renderHook(({ actorId, workspaceId }) =>
      useFrontstagePageCanvasNativePreparations({
        actorId, actorWorkspaceId: workspaceId,
        readPlan: { ...basePlan, workspaceId, requests: basePlan.requests.map((request) => ({ ...request, workspaceId })) },
        fetchSource, artifactCache, moduleRegistryFactory
      }), { initialProps: { actorId: 'actor-1', workspaceId: 'workspace-1' } });
    await waitFor(() => expect(result.current.preparations.getBlockSnapshot('block-1')).toMatchObject({ status: 'ready' }));
    const first = result.current.preparations;
    rerender({ actorId: 'actor-2', workspaceId: 'workspace-2' });
    await waitFor(() => expect(result.current.preparations.getBlockSnapshot('block-1')).toMatchObject({ status: 'ready' }));
    expect(result.current.preparations).not.toBe(first);
    expect(artifactCache.get.mock.calls.map(([identity]) => [identity.actorId, identity.workspaceId])).toEqual([
      ['actor-1', 'workspace-1'], ['actor-2', 'workspace-2']
    ]);
    expect(fetchSource.mock.calls.every((call) => call[2] === undefined)).toBe(true);
    expect(nativeRuntime.evaluate).toHaveBeenCalledTimes(2);
  });

  test('I1989-AC-static-style keeps the component and assets in one shared artifact flight', async () => {
    const artifact = createArtifact(['antd-style']);
    const asset: NativeReactResolvedModuleAsset = {
      module_source: 'antd-style',
      role: 'shadow_style',
      media_type: 'text/css',
      sha256: 'a'.repeat(64),
      url: 'frontend-module-style:static',
      bytes: new TextEncoder().encode('.css-static{color:#123456}').buffer
    };
    const resolveModuleAssets = vi.fn(async () => [asset]);
    const moduleRegistryFactory = vi.fn(
      (): NativeReactModuleRegistry => ({
        definitions: [],
        load: vi.fn(async () => ({})),
        resolveModuleMap: vi.fn(async () => ({})),
        resolveModuleAssets
      })
    );
    const artifactCache = {
      get: vi.fn(async (_identity: { module_policy_sha256: string }) => ({
        status: 'hit' as const,
        artifact
      })),
      put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
    };

    const { result } = renderHook(() =>
      useFrontstagePageCanvasNativePreparations({
        actorId: 'actor-1',
        actorWorkspaceId: 'workspace-1',
        readPlan: readPlan(2),
        maxConcurrent: 2,
        fetchSource: vi.fn(async (request) => ({
          block_id: request.blockId,
          page_id: request.pageId,
          source_code: SOURCE,
          source_sha256: null
        })),
        artifactCache,
        moduleRegistryFactory
      })
    );

    await waitFor(() =>
      expect(
        result.current.preparations.getBlockSnapshot('block-2')
      ).not.toBeNull()
    );
    await waitFor(() =>
      expect(
        ['block-1', 'block-2']
          .map((id) => result.current.preparations.getBlockSnapshot(id))
          .every((preparation) => preparation?.status === 'ready')
      ).toBe(true)
    );
    expect(nativeRuntime.evaluate).toHaveBeenCalledTimes(1);
    expect(moduleRegistryFactory).toHaveBeenCalledTimes(2);
    expect(resolveModuleAssets).toHaveBeenCalledOnce();
    expect(resolveModuleAssets).toHaveBeenCalledWith(['antd-style']);
    expect(
      ['block-1', 'block-2'].map((id) =>
        result.current.preparations.getBlockSnapshot(id)
      )
    ).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          prepared: expect.objectContaining({ moduleAssets: [asset] })
        }),
        expect.objectContaining({
          prepared: expect.objectContaining({ moduleAssets: [asset] })
        })
      ])
    );
  });
});

test('document visibility gates new scheduler work without a React owner change', async () => {
  const plan = readPlan();
  const artifact = createArtifact();
  const fetchSource = vi.fn(async () => ({
    block_id: 'block-1',
    page_id: 'page-1',
    source_code: SOURCE,
    source_sha256: null
  }));
  const artifactCache = {
    get: vi.fn(async () => ({ status: 'hit' as const, artifact })),
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });
  const visibility = vi
    .spyOn(document, 'visibilityState', 'get')
    .mockReturnValue('visible');
  const changeVisibility = (value: DocumentVisibilityState) => {
    visibility.mockReturnValue(value);
    act(() => document.dispatchEvent(new Event('visibilitychange')));
  };
  try {
    const initialProps: { readPlan: FrontstagePageCanvasBlockCodeReadPlan | null } = { readPlan: null };
    const { result, rerender, unmount } = renderHook(
      ({ readPlan }) =>
        useFrontstagePageCanvasNativePreparations({
          actorId: 'actor-1',
          actorWorkspaceId: 'workspace-1',
          readPlan,
          fetchSource,
          artifactCache,
          moduleRegistryFactory
        }),
      { initialProps }
    );
    const scheduler = result.current.preparations;
    changeVisibility('hidden');
    rerender({ readPlan: plan });
    expect(scheduler.getBlockSnapshot('block-1')?.status).toBe('idle');
    expect(fetchSource).not.toHaveBeenCalled();

    changeVisibility('visible');
    await waitFor(() =>
      expect(scheduler.getBlockSnapshot('block-1')?.status).toBe('ready')
    );
    expect(result.current.preparations).toBe(scheduler);
    expect(fetchSource).toHaveBeenCalledOnce();
    unmount();
  } finally {
    visibility.mockRestore();
  }
});

test('returning to a retained page validates its browser copy without recompiling or changing instance identity', async () => {
  const artifact = createArtifact();
  const plan = readPlan();
  const source = {
    block_id: 'block-1',
    page_id: 'page-1',
    source_code: SOURCE,
    source_sha256: null
  };
  const fetchSource = vi.fn(async () => source);
  const compile = vi.fn(async () => ({
    ok: true as const,
    artifact,
    diagnostics: [] as []
  }));
  const artifactCache = {
    get: vi.fn(async () => ({ status: 'hit' as const, artifact })),
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });
  const { result, rerender } = renderHook(
    ({ active }) =>
      useFrontstagePageCanvasNativePreparations({
        active,
        actorId: 'actor-1',
        actorWorkspaceId: 'workspace-1',
        readPlan: plan,
        fetchSource,
        compile,
        artifactCache,
        moduleRegistryFactory
      }),
    { initialProps: { active: true } }
  );
  await waitFor(() =>
    expect(
      result.current.preparations.getBlockSnapshot('block-1')?.status
    ).toBe('ready')
  );
  const original = result.current.preparations.getBlockSnapshot('block-1');
  rerender({ active: false });
  rerender({ active: true });
  await waitFor(() => expect(fetchSource).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(result.current.isValidating).toBe(false));
  expect(fetchSource).toHaveBeenLastCalledWith(
    plan.requests[0],
    expect.any(AbortSignal),
    source
  );
  expect(compile).not.toHaveBeenCalled();
  expect(result.current.preparations.getBlockSnapshot('block-1')).toBe(
    original
  );
  await act(async () => { result.current.refreshBlock('block-1'); });
  await waitFor(() => expect(compile).toHaveBeenCalledOnce());
  await waitFor(() =>
    expect(
      result.current.preparations.getBlockSnapshot('block-1')?.status
    ).toBe('ready')
  );
  rerender({ active: false });
  rerender({ active: true });
  await waitFor(() => expect(fetchSource).toHaveBeenCalledTimes(4));
  await waitFor(() => expect(result.current.isValidating).toBe(false));
  expect(compile).toHaveBeenCalledOnce();
});

test('failed return validation retains the runtime behind an error until explicit retry succeeds', async () => {
  const plan = readPlan();
  const artifact = createArtifact();
  const source = {
    block_id: 'block-1',
    page_id: 'page-1',
    source_code: SOURCE,
    source_sha256: null
  };
  let offline = false;
  const fetchSource = vi.fn(async () => {
    if (offline) throw new TypeError('Failed to fetch');
    return source;
  });
  const artifactCache = {
    get: vi.fn(async () => ({ status: 'hit' as const, artifact })),
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });
  const { result, rerender } = renderHook(
    ({ active }) =>
      useFrontstagePageCanvasNativePreparations({
        active,
        actorId: 'actor-1',
        actorWorkspaceId: 'workspace-1',
        readPlan: plan,
        fetchSource,
        artifactCache,
        moduleRegistryFactory
      }),
    { initialProps: { active: true } }
  );
  await waitFor(() =>
    expect(
      result.current.preparations.getBlockSnapshot('block-1')?.status
    ).toBe('ready')
  );
  const original = result.current.preparations.getBlockSnapshot('block-1');
  rerender({ active: false });
  offline = true;
  rerender({ active: true });
  await waitFor(() =>
    expect(result.current.validationError).toBeInstanceOf(Error)
  );
  expect(result.current.preparations.getBlockSnapshot('block-1')).toBe(
    original
  );
  expect(result.current.isValidating).toBe(false);
  offline = false;
  await act(async () => { result.current.retryValidation(); });
  await waitFor(() => expect(result.current.validationError).toBeNull());
  await waitFor(() => expect(result.current.isValidating).toBe(false));
  expect(fetchSource).toHaveBeenCalledTimes(3);
  expect(artifactCache.get).toHaveBeenCalledTimes(1);
  expect(result.current.preparations.getBlockSnapshot('block-1')).toBe(
    original
  );
});

test('prewarms block source reads while catalogEntries === null and reuses the single flight when catalog resolves', async () => {
  const basePlan = readPlan(3);
  const plan: FrontstagePageCanvasBlockCodeReadPlan = {
    ...basePlan,
    requests: basePlan.requests.map((request, slotIndex) => ({
      ...request,
      slotIndex
    }))
  };
  const artifact = createArtifact();
  const fetchSource = vi.fn(
    async (
      request: FrontstagePageCanvasBlockCodeReadPlan['requests'][number]
    ): Promise<ConsoleFrontstageBlockNodeCode> => ({
      block_id: request.blockId,
      page_id: request.pageId,
      source_code: SOURCE,
      source_sha256: null
    })
  );
  const artifactCache = {
    get: vi.fn(async () => ({ status: 'hit' as const, artifact, tier: 'l2' as const })),
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });

  const { result, rerender } = renderHook(
    ({ catalogEntries }) =>
      useFrontstagePageCanvasNativePreparations({
        actorId: 'actor-1',
        actorWorkspaceId: 'workspace-1',
        readPlan: plan,
        catalogEntries,
        fetchSource,
        artifactCache,
        moduleRegistryFactory
      }),
    {
      initialProps: {
        catalogEntries: null as
          | readonly import('../../lib/block-catalog').NormalizedFrontstageBlockCatalogEntry[]
          | null
          | undefined
      }
    }
  );

  await waitFor(() => expect(fetchSource).toHaveBeenCalledTimes(3));
  expect(result.current.preparations.getBlockSnapshot('block-1')).toBeNull();

  rerender({ catalogEntries: undefined });

  await waitFor(() =>
    expect(
      ['block-1', 'block-2', 'block-3'].every(
        (id) =>
          result.current.preparations.getBlockSnapshot(id)?.status === 'ready'
      )
    ).toBe(true)
  );
  expect(fetchSource).toHaveBeenCalledTimes(3);
});

test('passes persisted conditional source from sourceCache on reload while still revalidating ACL/freshness with fetchSource', async () => {
  const { IDBFactory } = await import('fake-indexeddb');
  const { sha256Text } = await import('@1flowbase/page-runtime');
  const { FrontstageNativeBlockSourceCache } = await import(
    '../../lib/runtime-cache/native-block-source-cache'
  );
  const indexedDbFactory = new IDBFactory();
  const plan = readPlan();
  const artifact = createArtifact();
  const verifiedSource: ConsoleFrontstageBlockNodeCode = {
    block_id: 'block-1',
    page_id: 'page-1',
    source_code: SOURCE,
    source_sha256: sha256Text(SOURCE)
  };
  const artifactCache = {
    get: vi.fn(async () => ({ status: 'hit' as const, artifact, tier: 'l2' as const })),
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });

  const firstFetchSource = vi.fn(async () => verifiedSource);
  const firstCache = new FrontstageNativeBlockSourceCache({
    databaseName: 'test-reload-conditional',
    indexedDbFactory
  });
  const { result: firstResult, unmount: unmountFirst } = renderHook(() =>
    useFrontstagePageCanvasNativePreparations({
      actorId: 'actor-1',
      actorWorkspaceId: 'workspace-1',
      readPlan: plan,
      sourceCache: firstCache,
      fetchSource: firstFetchSource,
      artifactCache,
      moduleRegistryFactory
    })
  );
  await waitFor(() =>
    expect(
      firstResult.current.preparations.getBlockSnapshot('block-1')?.status
    ).toBe('ready')
  );
  expect(firstFetchSource).toHaveBeenCalledWith(
    plan.requests[0],
    expect.any(AbortSignal),
    undefined
  );
  unmountFirst();

  // Simulate full browser reload: new hook instance + new cache instance sharing IndexedDB
  const reloadFetchSource = vi.fn(
    async (
      _req: unknown,
      _signal: AbortSignal,
      cached?: ConsoleFrontstageBlockNodeCode
    ) => cached ?? verifiedSource
  );
  const reloadedCache = new FrontstageNativeBlockSourceCache({
    databaseName: 'test-reload-conditional',
    indexedDbFactory
  });
  const { result: secondResult, unmount: unmountSecond } = renderHook(() =>
    useFrontstagePageCanvasNativePreparations({
      actorId: 'actor-1',
      actorWorkspaceId: 'workspace-1',
      readPlan: plan,
      sourceCache: reloadedCache,
      fetchSource: reloadFetchSource,
      artifactCache,
      moduleRegistryFactory
    })
  );
  await waitFor(() =>
    expect(
      secondResult.current.preparations.getBlockSnapshot('block-1')?.status
    ).toBe('ready')
  );
  expect(reloadFetchSource).toHaveBeenCalledOnce();
  expect(reloadFetchSource).toHaveBeenCalledWith(
    plan.requests[0],
    expect.any(AbortSignal),
    expect.objectContaining({
      block_id: 'block-1',
      source_code: SOURCE,
      source_sha256: verifiedSource.source_sha256
    })
  );
  unmountSecond();
});

test('consumes 1-RTT startup-block-code-cache even when IndexedDB holds stale source, and never serves stale startup code on edit or refresh within 30s', async () => {
  const { IDBFactory } = await import('fake-indexeddb');
  const { sha256Text } = await import('@1flowbase/page-runtime');
  const { FrontstageNativeBlockSourceCache } = await import(
    '../../lib/runtime-cache/native-block-source-cache'
  );
  const {
    clearStartupPrefetchedBlockNodeCodes,
    seedStartupPrefetchedBlockNodeCodes
  } = await import('../../api/startup-block-code-cache');
  const { notifyFrontstageSourceChange } = await import(
    '../../lib/runtime-cache/source-changes'
  );

  apiClientMocks.revalidateBlockNodeCode.mockReset();
  clearStartupPrefetchedBlockNodeCodes();

  const indexedDbFactory = new IDBFactory();
  const plan = readPlan();
  const staleSource = 'export default function Block() { return "v1-stale"; }';
  const bootstrapFreshSource =
    'export default function Block() { return "v2-bootstrap"; }';
  const studioEditedSource =
    'export default function Block() { return "v3-edited"; }';
  const refreshedDbSource =
    'export default function Block() { return "v4-ai-db"; }';

  // Seed IndexedDB with stale v1 source (simulating warm browser reload)
  const warmCache = new FrontstageNativeBlockSourceCache({
    databaseName: 'test-bootstrap-warm-idb',
    indexedDbFactory
  });
  await warmCache.put(
    {
      actorId: 'actor-1',
      workspaceId: 'workspace-1',
      requestId: 'request-1'
    },
    {
      block_id: 'block-1',
      page_id: 'page-1',
      source_code: staleSource,
      source_sha256: sha256Text(staleSource)
    }
  );

  // Seed 1-RTT bootstrap block_codes at t=0 with v2 live DB source
  seedStartupPrefetchedBlockNodeCodes({
    actorId: 'actor-1',
    workspaceId: 'workspace-1',
    pageId: 'page-1',
    codes: [
      {
        block_id: 'block-1',
        page_id: 'page-1',
        source_code: bootstrapFreshSource,
        source_sha256: sha256Text(bootstrapFreshSource)
      }
    ]
  });

  const compiledSources: string[] = [];
  const compile = vi.fn(async (input: { source: string }) => {
    compiledSources.push(input.source);
    return {
      ok: true as const,
      artifact: createArtifact(),
      diagnostics: [] as []
    };
  });
  const artifactCache = {
    get: vi.fn(async () => ({
      status: 'miss' as const,
      reason: 'not_found' as const
    })),
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });

  const reloadedCache = new FrontstageNativeBlockSourceCache({
    databaseName: 'test-bootstrap-warm-idb',
    indexedDbFactory
  });
  const { result, unmount } = renderHook(() =>
    useFrontstagePageCanvasNativePreparations({
      actorId: 'actor-1',
      actorWorkspaceId: 'workspace-1',
      readPlan: plan,
      sourceCache: reloadedCache,
      compile,
      artifactCache,
      moduleRegistryFactory
    })
  );

  // 1. Warm IndexedDB reload consumes v2 bootstrap source with ZERO /code HTTP calls!
  await waitFor(() =>
    expect(
      result.current.preparations.getBlockSnapshot('block-1')?.status
    ).toBe('ready')
  );
  expect(apiClientMocks.revalidateBlockNodeCode).not.toHaveBeenCalled();
  expect(compiledSources).toEqual([bootstrapFreshSource]);

  // 2. JSX Studio save within 30s of startup hits live backend (v3), never stale v2!
  apiClientMocks.revalidateBlockNodeCode.mockResolvedValueOnce({
    status: 'modified',
    value: {
      block_id: 'block-1',
      page_id: 'page-1',
      source_code: studioEditedSource,
      source_sha256: sha256Text(studioEditedSource)
    }
  });
  act(() => {
    notifyFrontstageSourceChange({
      workspaceId: 'workspace-1',
      pageId: 'page-1',
      blockId: 'block-1'
    });
  });
  await waitFor(() =>
    expect(compiledSources).toEqual([bootstrapFreshSource, studioEditedSource])
  );
  expect(apiClientMocks.revalidateBlockNodeCode).toHaveBeenCalledTimes(1);

  // 3. Explicit refreshBlock within 30s pulls latest AI DB source (v4), never stale v2!
  apiClientMocks.revalidateBlockNodeCode.mockResolvedValueOnce({
    status: 'modified',
    value: {
      block_id: 'block-1',
      page_id: 'page-1',
      source_code: refreshedDbSource,
      source_sha256: sha256Text(refreshedDbSource)
    }
  });
  act(() => {
    result.current.refreshBlock('block-1');
  });
  await waitFor(() =>
    expect(compiledSources).toEqual([
      bootstrapFreshSource,
      studioEditedSource,
      refreshedDbSource
    ])
  );
  expect(apiClientMocks.revalidateBlockNodeCode).toHaveBeenCalledTimes(2);

  unmount();
  clearStartupPrefetchedBlockNodeCodes();
});

test('warm artifactCache hit via known source_sha256 skips both /code network revalidation and compiler Worker invocation', async () => {
  nativeRuntime.evaluate.mockImplementation(async (art: unknown) => ({
    ok: true as const,
    artifact: art,
    component: () => null,
    diagnostics: [] as []
  }));
  const digest = 'a'.repeat(64);
  const artifact = {
    ...createArtifact(),
    identity: {
      source_sha256: digest,
      compiler_abi: 'compiler',
      runtime_abi: 'runtime'
    }
  } as unknown as NativeReactComponentArtifact;
  const artifactGet = vi.fn(async () => ({
    status: 'hit' as const,
    tier: 'l2' as const,
    artifact
  }));
  const artifactCache = {
    get: artifactGet,
    put: vi.fn(async () => ({ status: 'stored' as const, byteSize: 1 }))
  };
  const compile = vi.fn();
  const moduleRegistryFactory = (): NativeReactModuleRegistry => ({
    definitions: [],
    load: vi.fn(async () => ({})),
    resolveModuleMap: vi.fn(async () => ({})),
    resolveModuleAssets: vi.fn(async () => [])
  });
  apiClientMocks.revalidateBlockNodeCode.mockClear();

  const plan = readPlan(1);
  plan.requests[0]!.source_sha256 = digest;

  const { result, unmount } = renderHook(() =>
    useFrontstagePageCanvasNativePreparations({
      actorId: 'actor-1',
      actorWorkspaceId: 'workspace-1',
      readPlan: plan,
      artifactCache,
      compile,
      moduleRegistryFactory
    })
  );

  await waitFor(() =>
    expect(
      result.current.preparations.getBlockSnapshot('block-1')
    ).toMatchObject({ status: 'ready' })
  );
  expect(artifactGet).toHaveBeenCalledOnce();
  expect(apiClientMocks.revalidateBlockNodeCode).not.toHaveBeenCalled();
  expect(compile).not.toHaveBeenCalled();
  unmount();
});

function readPlan(count = 1): FrontstagePageCanvasBlockCodeReadPlan {
  return {
    workspaceId: 'workspace-1',
    pageId: 'page-1',
    requests: Array.from({ length: count }, (_, index) => {
      const sequence = index + 1;
      return {
        requestId: `request-${sequence}`,
        workspaceId: 'workspace-1',
        pageId: 'page-1',
        blockId: `block-${sequence}`,
        sourceBlockId: `block-${sequence}`,
        codeRef: 'code-1',
        sourceCodeRef: 'code-1',
        runtimeEntry: 'default',
        runtimeKind: 'native_react',
        order: 0,
        sourceIndex: 0,
        slotIndex: 0,
        installationId: null,
        providerCode: null,
        pluginId: null,
        pluginVersion: null,
        contributionCode: 'block'
      };
    })
  };
}

function createArtifact(
  moduleSources: string[] = []
): NativeReactComponentArtifact {
  return {
    identity: {
      source_sha256: 'source-sha',
      compiler_abi: 'compiler',
      runtime_abi: 'runtime'
    },
    program: {
      injectedModules: moduleSources.map((source) => ({ source }))
    }
  } as unknown as NativeReactComponentArtifact;
}
