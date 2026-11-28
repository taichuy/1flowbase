import {
  type NativeReactArtifactEvaluationResult,
  type NativeReactComponentArtifact,
  type NativeReactResolvedModuleAsset
} from '@1flowbase/page-runtime/browser';

import { i18nText } from '../../../../shared/i18n/text';

import {
  createFrontstageRuntimeDemandCandidates,
  resolveFrontstageRuntimeDemand,
  resolveFrontstageRuntimePreparationKind,
  type FrontstageRuntimeDemandByBlockId,
  type FrontstageRuntimeDemandPriority
} from './runtime-demand';
import type {
  FrontstageNativeRuntimeObservationStage,
  FrontstageRuntimeObservationCacheTier,
  FrontstageRuntimeObservationContext
} from './runtime-observation';
import type { PreparedTrustedFrontendContribution } from '../native-adapter/native-trusted-block-contribution-lifecycle';
import { discoverTrustedFrontendContribution } from '../native-adapter/native-trusted-block-contribution-lifecycle';
import type { NormalizedFrontstageBlockCatalogEntry } from '../block-catalog';
import type { FrontstagePageCanvasBlockCodeReadRequest } from './runtime-source';

export type FrontstageNativePreparationStage =
  | 'idle'
  | 'source_fetch'
  | 'artifact_lookup'
  | 'compile'
  | 'module_resolve'
  | 'ready'
  | 'failed'
  | 'disposed';

export type FrontstageNativePreparationActiveStage = Exclude<
  FrontstageNativePreparationStage,
  'idle' | 'ready' | 'failed' | 'disposed'
>;

export interface FrontstageNativeInstanceIdentityInput {
  sourceSha256: string;
  compilerAbi: string;
  runtimeAbi: string;
}

export interface FrontstageNativeInstanceMountIntent {
  blockId: string;
  slotIndex: number;
  identityInput: FrontstageNativeInstanceIdentityInput;
}

export interface FrontstageNativePreparedRuntime {
  artifact: NativeReactComponentArtifact;
  component: Extract<
    NativeReactArtifactEvaluationResult,
    { ok: true }
  >['component'];
  identityInput: FrontstageNativeInstanceIdentityInput;
  artifactCacheTier: 'l1' | 'l2' | 'miss';
  moduleAssets: NativeReactResolvedModuleAsset[];
  moduleSources: string[];
  contribution?: PreparedTrustedFrontendContribution;
}

/** Only failed source reads may keep an already mounted, hidden runtime. */
export class FrontstageNativeSourceReadError extends Error {
  readonly retryable: boolean;

  constructor(cause: unknown) {
    super(toError(cause).message, { cause });
    this.name = 'FrontstageNativeSourceReadError';
    const status =
      cause && typeof cause === 'object' && 'status' in cause
        ? cause.status
        : undefined;
    this.retryable =
      typeof status !== 'number' ||
      status === 0 ||
      status === 408 ||
      status === 429 ||
      status >= 500;
  }
}

export function prepareFrontstageNativeContribution(
  catalogEntries: readonly NormalizedFrontstageBlockCatalogEntry[],
  request: FrontstagePageCanvasBlockCodeReadRequest,
  workspaceId: string
): PreparedTrustedFrontendContribution {
  const catalogEntry = catalogEntries.find(
    (entry) =>
      entry.installationId === request.installationId &&
      entry.providerCode === request.providerCode &&
      entry.pluginId === request.pluginId &&
      entry.pluginVersion === request.pluginVersion &&
      entry.contributionCode === request.contributionCode
  );
  if (!catalogEntry) {
    throw new Error(i18nText('frontstage', 'auto.runtime_preview_unavailable'));
  }
  return discoverTrustedFrontendContribution(catalogEntry.raw, {
    workspaceId,
    installationId: request.installationId ?? '',
    providerCode: request.providerCode ?? '',
    pluginId: request.pluginId ?? '',
    pluginVersion: request.pluginVersion ?? '',
    contributionCode: request.contributionCode
  }).prepare();
}

interface FrontstageNativePreparationSnapshotBase {
  blockId: string;
  slotIndex: number;
  priority: FrontstageRuntimeDemandPriority;
  generation: number;
  observationContext?: FrontstageRuntimeObservationContext;
}

export type FrontstageNativePreparationSnapshot =
  | (FrontstageNativePreparationSnapshotBase & { status: 'idle' })
  | (FrontstageNativePreparationSnapshotBase & {
      status: FrontstageNativePreparationActiveStage;
    })
  | (FrontstageNativePreparationSnapshotBase & {
      status: 'ready';
      prepared: FrontstageNativePreparedRuntime;
      mountIntent: FrontstageNativeInstanceMountIntent | null;
    })
  | (FrontstageNativePreparationSnapshotBase & {
      status: 'failed';
      failedStage: FrontstageNativePreparationActiveStage;
      error: Error;
    })
  | (FrontstageNativePreparationSnapshotBase & { status: 'disposed' });

/** Read-only per-Block view; ordering and task control remain with the scheduler. */
export interface FrontstageNativePreparationSource {
  getBlockSnapshot(blockId: string): FrontstageNativePreparationSnapshot | null;
  subscribeBlock(blockId: string, listener: () => void): () => void;
}

export interface FrontstageNativePreparationTask {
  blockId: string;
  slotIndex: number;
  identity: string;
  explicitRefresh?: boolean;
  observationContext?: FrontstageRuntimeObservationContext;
  observe?(input: {
    stage: FrontstageNativeRuntimeObservationStage;
    generation: number;
    cacheTier?: FrontstageRuntimeObservationCacheTier;
    timestampMs: number;
    durationMs: number;
  }): void;
  prepare(
    signal: AbortSignal,
    enterStage: (
      stage: FrontstageNativePreparationActiveStage,
      cacheTier?: FrontstageRuntimeObservationCacheTier
    ) => Promise<void>
  ): Promise<FrontstageNativePreparedRuntime>;
}

interface ScheduledPreparation {
  task: FrontstageNativePreparationTask;
  priority: FrontstageRuntimeDemandPriority;
  generation: number;
  snapshot: FrontstageNativePreparationSnapshot;
  abortController: AbortController | null;
  observedAtMs: number;
}

export const DEFAULT_FRONTSTAGE_NATIVE_PREPARATION_CONCURRENCY = 4;
const FRONTSTAGE_MAIN_THREAD_FRAME_BUDGET_MS = 8;
const DEFAULT_MAX_MOUNTED_COMMITS_PER_FRAME = 2;
const FRONTSTAGE_NATIVE_INTERACTION_LEASE_MS = 200;
const FALLBACK_FRAME_INTERVAL_MS = 16;

export interface FrontstageNativePreparationSchedulerOptions {
  frameBudgetMs?: number;
  maxMountedCommitsPerFrame?: number;
  now?: () => number;
  nextFrame?: (signal: AbortSignal) => Promise<void>;
}

interface MainThreadAdmissionItem {
  readonly current: ScheduledPreparation;
  readonly generation: number;
  readonly abortController: AbortController;
  readonly kind: 'module_resolve' | 'commit';
  readonly mountsDom: boolean;
  readonly order: number;
  readonly execute: () => void;
  readonly resolve: () => void;
  readonly reject: (reason: unknown) => void;
}

/** Owns one page's bounded Native React preparation queue; React roots belong to P2. */
export class FrontstageNativePreparationScheduler implements FrontstageNativePreparationSource {
  private readonly scheduled = new Map<string, ScheduledPreparation>();
  private readonly listeners = new Set<() => void>();
  private readonly blockListeners = new Map<string, Set<() => void>>();
  private readonly mainThreadQueue: MainThreadAdmissionItem[] = [];
  private mainThreadFlushing = false;
  private mainThreadFlushController: AbortController | null = null;
  private mainThreadSerial = 0;
  private visible = true;
  private interactionLeaseUntilMs = 0;
  private readonly frameBudgetMs: number;
  private readonly maxMountedCommitsPerFrame: number;
  private readonly nowMs: () => number;
  private readonly nextFrameFn: (signal: AbortSignal) => Promise<void>;

  constructor(
    readonly maxConcurrent = DEFAULT_FRONTSTAGE_NATIVE_PREPARATION_CONCURRENCY,
    options: FrontstageNativePreparationSchedulerOptions = {}
  ) {
    if (!Number.isSafeInteger(maxConcurrent) || maxConcurrent < 1) {
      throw new Error(
        'Native preparation concurrency must be a positive integer.'
      );
    }
    this.frameBudgetMs =
      options.frameBudgetMs ?? FRONTSTAGE_MAIN_THREAD_FRAME_BUDGET_MS;
    this.maxMountedCommitsPerFrame =
      options.maxMountedCommitsPerFrame ??
      DEFAULT_MAX_MOUNTED_COMMITS_PER_FRAME;
    this.nowMs =
      options.now ??
      (() =>
        typeof performance !== 'undefined' ? performance.now() : Date.now());
    this.nextFrameFn = options.nextFrame ?? waitForNextAnimationFrame;
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  getBlockSnapshot(
    blockId: string
  ): FrontstageNativePreparationSnapshot | null {
    return this.scheduled.get(blockId)?.snapshot ?? null;
  }

  subscribeBlock(blockId: string, listener: () => void): () => void {
    let listeners = this.blockListeners.get(blockId);
    if (!listeners) {
      listeners = new Set();
      this.blockListeners.set(blockId, listeners);
    }
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0) this.blockListeners.delete(blockId);
    };
  }

  /** Gives browser input and ready-instance updates priority over new heavy stages. */
  noteInteraction(): void {
    this.interactionLeaseUntilMs = Math.max(
      this.interactionLeaseUntilMs,
      Date.now() + FRONTSTAGE_NATIVE_INTERACTION_LEASE_MS
    );
  }

  getSnapshots(): FrontstageNativePreparationSnapshot[] {
    return [...this.scheduled.values()]
      .sort(
        (left, right) =>
          left.priority - right.priority ||
          left.task.slotIndex - right.task.slotIndex
      )
      .map(({ snapshot }) => snapshot);
  }

  reconcile(
    tasks: readonly FrontstageNativePreparationTask[],
    demands: FrontstageRuntimeDemandByBlockId | undefined
  ): void {
    const changedBlockIds = new Set<string>();
    const nextBlockIds = new Set(tasks.map(({ blockId }) => blockId));
    for (const [blockId, current] of this.scheduled) {
      if (!nextBlockIds.has(blockId)) {
        current.abortController?.abort();
        current.generation += 1;
        current.snapshot = this.snapshot(current, 'disposed');
        this.scheduled.delete(blockId);
        changedBlockIds.add(blockId);
      }
    }

    for (const task of tasks) {
      const priority = resolveFrontstageRuntimeDemand(
        demands,
        task.blockId,
        task.slotIndex
      );
      let current = this.scheduled.get(task.blockId);
      if (!current) {
        current = {
          task,
          priority,
          generation: 0,
          snapshot: {
            blockId: task.blockId,
            slotIndex: task.slotIndex,
            priority,
            generation: 0,
            status: 'idle'
          },
          abortController: null,
          observedAtMs: 0
        };
        this.scheduled.set(task.blockId, current);
        changedBlockIds.add(task.blockId);
      } else if (current.task.identity !== task.identity) {
        current.abortController?.abort();
        current.task = task;
        current.priority = priority;
        current.generation += 1;
        current.abortController = null;
        current.snapshot = this.snapshot(current, 'idle');
        changedBlockIds.add(task.blockId);
      } else {
        const placementChanged =
          current.priority !== priority ||
          current.task.slotIndex !== task.slotIndex ||
          !sameObservationContext(
            current.task.observationContext,
            task.observationContext
          );
        current.task = task;
        current.priority = priority;
        const snapshot = current.snapshot;
        if (placementChanged && snapshot.status === 'ready') {
          current.snapshot = this.readySnapshot(
            current,
            snapshot.prepared,
            snapshot.mountIntent
          );
          changedBlockIds.add(task.blockId);
        } else if (placementChanged) {
          current.snapshot = {
            ...current.snapshot,
            ...this.baseSnapshot(current)
          };
          changedBlockIds.add(task.blockId);
        }
      }

      if (resolveFrontstageRuntimePreparationKind(priority) === 'dormant') {
        if (current.abortController) {
          current.abortController.abort();
          current.abortController = null;
          current.generation += 1;
          changedBlockIds.add(task.blockId);
        }
        if (
          current.snapshot.status !== 'ready' &&
          current.snapshot.status !== 'idle'
        ) {
          current.snapshot = this.snapshot(current, 'idle');
          changedBlockIds.add(task.blockId);
        }
      }
    }
    if (changedBlockIds.size > 0) this.emit(changedBlockIds);
    this.pump();
  }

  setPageVisible(visible: boolean): void {
    if (this.visible === visible) return;
    this.visible = visible;
    if (visible) this.pump();
  }

  /** Suspend pending work without discarding a mounted, ready runtime. */
  suspend(): void {
    this.visible = false;
    const changed: string[] = [];
    for (const current of this.scheduled.values()) {
      if (!current.abortController) continue;
      current.abortController.abort();
      current.abortController = null;
      if (current.snapshot.status !== 'ready') {
        current.generation += 1;
        current.snapshot = this.snapshot(current, 'idle');
        changed.push(current.task.blockId);
      }
    }
    this.emit(changed);
  }

  /** ACL/version checks complete before the retained canvas is revealed. */
  async revalidate(): Promise<Error | null> {
    const errors = await Promise.all(
      [...this.scheduled.values()]
        .filter(
          (current) =>
            current.snapshot.status === 'ready' && !current.abortController
        )
        .map((current) => this.start(current, true))
    );
    return errors.find((error) => error !== null) ?? null;
  }

  retry(blockId: string): void {
    const current = this.scheduled.get(blockId);
    if (!current) return;
    current.abortController?.abort();
    current.abortController = null;
    current.generation += 1;
    current.snapshot = this.snapshot(current, 'idle');
    this.emit([current.task.blockId]);
    this.pump();
  }

  dispose(): void {
    this.mainThreadFlushController?.abort();
    this.mainThreadFlushController = null;
    for (const queued of this.mainThreadQueue.splice(0)) {
      queued.reject(new DOMException('Preparation aborted.', 'AbortError'));
    }
    for (const current of this.scheduled.values()) {
      current.abortController?.abort();
      current.abortController = null;
      current.generation += 1;
      current.snapshot = this.snapshot(current, 'disposed');
    }
    const blockIds = [...this.scheduled.keys()];
    this.scheduled.clear();
    this.emit(blockIds);
  }

  private pump(): void {
    if (!this.visible) return;
    const running = [...this.scheduled.values()].filter(
      ({ abortController }) => abortController !== null
    ).length;
    const available = this.maxConcurrent - running;
    if (available <= 0) return;

    const candidates = createFrontstageRuntimeDemandCandidates(
      [...this.scheduled.values()].map((current) => ({
        blockId: current.task.blockId,
        slotIndex: current.task.slotIndex,
        current
      })),
      Object.fromEntries(
        [...this.scheduled.values()].map((current) => [
          current.task.blockId,
          current.priority
        ])
      )
    )
      .filter(({ value: { current } }) => current.snapshot.status === 'idle')
      .sort(
        (left, right) =>
          Number(Boolean(right.value.current.task.explicitRefresh)) -
          Number(Boolean(left.value.current.task.explicitRefresh))
      )
      .slice(0, available);

    for (const {
      value: { current }
    } of candidates)
      this.start(current);
  }

  private start(
    current: ScheduledPreparation,
    revalidating = false
  ): Promise<Error | null> {
    const retained =
      revalidating && current.snapshot.status === 'ready'
        ? current.snapshot
        : null;
    const abortController = new AbortController();
    const generation = current.generation;
    current.abortController = abortController;
    if (!retained) current.snapshot = this.snapshot(current, 'source_fetch');
    current.observedAtMs = Date.now();
    this.observe(current, generation, 'source_fetch', 'network');
    this.emit([current.task.blockId]);

    const enterStage = async (
      stage: FrontstageNativePreparationActiveStage,
      cacheTier?: FrontstageRuntimeObservationCacheTier
    ) => {
      if (stage === 'module_resolve') {
        await this.enqueueMainThreadWork(
          current,
          generation,
          abortController,
          'module_resolve',
          false,
          () => {
            if (!retained) current.snapshot = this.snapshot(current, stage);
            this.observe(current, generation, stage, cacheTier);
            this.emit([current.task.blockId]);
          }
        );
        return;
      }
      if (!this.isCurrent(current, generation, abortController)) {
        throw new DOMException('Preparation aborted.', 'AbortError');
      }
      if (!retained) current.snapshot = this.snapshot(current, stage);
      this.observe(current, generation, stage, cacheTier);
      this.emit([current.task.blockId]);
    };
    return current.task
      .prepare(abortController.signal, enterStage)
      .then(async (prepared) => {
        const unchanged = Boolean(
          retained &&
          retained.prepared.component === prepared.component &&
          retained.prepared.identityInput.sourceSha256 ===
            prepared.identityInput.sourceSha256
        );
        // Returning to unchanged DOM needs no mount/evaluation scheduling turn.
        if (unchanged && retained) {
          if (!this.isCurrent(current, generation, abortController))
            return null;
          current.abortController = null;
          current.snapshot = retained;
          this.emit([current.task.blockId]);
          this.pump();
          return null;
        }
        const mountsDom = retained !== null || current.priority <= 1;
        await this.enqueueMainThreadWork(
          current,
          generation,
          abortController,
          'commit',
          mountsDom,
          () => {
            current.abortController = null;
            if (retained) current.generation += 1;
            current.snapshot = this.readySnapshot(current, prepared);
            this.emit([current.task.blockId]);
          }
        );
        this.pump();
        return null;
      })
      .catch((error: unknown) => {
        if (!this.isCurrent(current, generation, abortController)) return null;
        if (
          retained &&
          error instanceof FrontstageNativeSourceReadError &&
          error.retryable
        ) {
          current.abortController = null;
          current.snapshot = retained;
          this.emit([current.task.blockId]);
          return error;
        }
        const failedStage =
          current.snapshot.status === 'source_fetch' ||
          current.snapshot.status === 'artifact_lookup' ||
          current.snapshot.status === 'compile' ||
          current.snapshot.status === 'module_resolve'
            ? current.snapshot.status
            : 'source_fetch';
        current.abortController = null;
        current.snapshot = {
          ...this.baseSnapshot(current),
          status: 'failed',
          failedStage,
          error: toError(error)
        };
        this.emit([current.task.blockId]);
        this.pump();
        return null;
      });
  }

  private enqueueMainThreadWork(
    current: ScheduledPreparation,
    generation: number,
    abortController: AbortController,
    kind: 'module_resolve' | 'commit',
    mountsDom: boolean,
    execute: () => void
  ): Promise<void> {
    if (!this.isCurrent(current, generation, abortController)) {
      return Promise.reject(
        abortController.signal.reason ??
          new DOMException('Preparation aborted.', 'AbortError')
      );
    }
    return new Promise<void>((resolve, reject) => {
      const onAbort = () => {
        const index = this.mainThreadQueue.indexOf(item);
        if (index >= 0) this.mainThreadQueue.splice(index, 1);
        reject(
          abortController.signal.reason ??
            new DOMException('Preparation aborted.', 'AbortError')
        );
      };
      const item: MainThreadAdmissionItem = {
        current,
        generation,
        abortController,
        kind,
        mountsDom,
        order: ++this.mainThreadSerial,
        execute,
        resolve: () => {
          abortController.signal.removeEventListener('abort', onAbort);
          resolve();
        },
        reject: (reason) => {
          abortController.signal.removeEventListener('abort', onAbort);
          reject(reason);
        }
      };
      abortController.signal.addEventListener('abort', onAbort, { once: true });
      this.mainThreadQueue.push(item);
      if (!this.mainThreadFlushing) {
        void this.flushMainThreadQueue();
      }
    });
  }

  private sortMainThreadQueue(): void {
    if (this.mainThreadQueue.length <= 1) return;
    this.mainThreadQueue.sort(
      (left, right) =>
        Number(Boolean(right.current.task.explicitRefresh)) -
          Number(Boolean(left.current.task.explicitRefresh)) ||
        left.current.priority - right.current.priority ||
        (left.kind === right.kind ? 0 : left.kind === 'commit' ? -1 : 1) ||
        left.current.task.slotIndex - right.current.task.slotIndex ||
        left.order - right.order
    );
  }

  private async flushMainThreadQueue(): Promise<void> {
    this.mainThreadFlushing = true;
    const flushController = new AbortController();
    this.mainThreadFlushController = flushController;
    try {
      // Yield one initial macrotask turn so concurrent microtask completions
      // coalesce and sort by (priority, slotIndex) before Frame 1 begins.
      this.sortMainThreadQueue();
      const firstPriority =
        this.mainThreadQueue[0] &&
        (this.mainThreadQueue[0].current.task.explicitRefresh ||
          this.mainThreadQueue[0].current.priority <= 1)
          ? 'user-visible'
          : 'background';
      await schedulePreparationTurn(firstPriority, flushController.signal);

      let frameConsumedMs = 0;
      let frameMountedCommits = 0;
      let frameAdmissions = 0;

      while (
        this.mainThreadQueue.length > 0 &&
        !flushController.signal.aborted
      ) {
        this.sortMainThreadQueue();
        const next = this.mainThreadQueue[0]!;
        if (
          !this.isCurrent(next.current, next.generation, next.abortController)
        ) {
          this.mainThreadQueue.shift();
          next.reject(new DOMException('Preparation aborted.', 'AbortError'));
          continue;
        }

        while (
          !next.current.task.explicitRefresh &&
          Date.now() < this.interactionLeaseUntilMs
        ) {
          await waitForPreparationTurn(
            this.interactionLeaseUntilMs - Date.now(),
            flushController.signal
          );
          frameConsumedMs = 0;
          frameMountedCommits = 0;
          frameAdmissions = 0;
          this.sortMainThreadQueue();
          if (this.mainThreadQueue[0] !== next) break;
        }
        if (this.mainThreadQueue[0] !== next) continue;
        if (
          !this.isCurrent(next.current, next.generation, next.abortController)
        ) {
          this.mainThreadQueue.shift();
          next.reject(new DOMException('Preparation aborted.', 'AbortError'));
          continue;
        }

        const exceedsTimeBudget =
          frameAdmissions > 0 && frameConsumedMs >= this.frameBudgetMs;
        const exceedsMountQuantum =
          next.mountsDom &&
          frameMountedCommits >= this.maxMountedCommitsPerFrame;
        const inputPending =
          frameAdmissions > 0 &&
          !next.current.task.explicitRefresh &&
          isBrowserInputPending();

        if (exceedsTimeBudget || exceedsMountQuantum || inputPending) {
          await this.nextFrameFn(flushController.signal);
          frameConsumedMs = 0;
          frameMountedCommits = 0;
          frameAdmissions = 0;
          continue;
        }

        if (next.current.priority >= 2 && frameMountedCommits > 0) {
          await schedulePreparationTurn('background', flushController.signal);
          frameConsumedMs = 0;
          frameMountedCommits = 0;
          frameAdmissions = 0;
          continue;
        }

        const nextIndex = this.mainThreadQueue.indexOf(next);
        if (nextIndex < 0) continue;
        this.mainThreadQueue.splice(nextIndex, 1);
        if (
          !this.isCurrent(next.current, next.generation, next.abortController)
        ) {
          next.reject(new DOMException('Preparation aborted.', 'AbortError'));
          continue;
        }

        frameAdmissions += 1;
        if (next.mountsDom) {
          frameMountedCommits += 1;
        }
        const execStartMs = this.nowMs();
        try {
          next.execute();
          next.resolve();
        } catch (error) {
          next.reject(error);
        }
        // Include synchronous commit + microtask evaluation chain in active CPU budget,
        // never counting idle macrotask timer sleep as main-thread blocking time.
        await Promise.resolve();
        frameConsumedMs += Math.max(0, this.nowMs() - execStartMs);
      }
    } catch {
      // Aborted via dispose(); queued items already rejected.
    } finally {
      if (this.mainThreadFlushController === flushController) {
        this.mainThreadFlushController = null;
      }
      this.mainThreadFlushing = false;
      if (this.mainThreadQueue.length > 0) {
        void this.flushMainThreadQueue();
      }
    }
  }

  private isCurrent(
    current: ScheduledPreparation,
    generation: number,
    abortController: AbortController
  ): boolean {
    return (
      !abortController.signal.aborted &&
      current.generation === generation &&
      current.abortController === abortController &&
      this.scheduled.get(current.task.blockId) === current
    );
  }

  private observe(
    current: ScheduledPreparation,
    generation: number,
    stage: FrontstageNativePreparationActiveStage,
    cacheTier?: FrontstageRuntimeObservationCacheTier
  ): void {
    const timestampMs = Date.now();
    current.task.observe?.({
      stage,
      generation,
      cacheTier,
      timestampMs,
      durationMs: Math.max(0, timestampMs - current.observedAtMs)
    });
    current.observedAtMs = timestampMs;
  }

  private readySnapshot(
    current: ScheduledPreparation,
    prepared: FrontstageNativePreparedRuntime,
    retainedMountIntent: FrontstageNativeInstanceMountIntent | null = null
  ): FrontstageNativePreparationSnapshot {
    const shouldRetainMount =
      retainedMountIntent !== null || current.priority <= 1;
    return {
      ...this.baseSnapshot(current),
      status: 'ready',
      prepared,
      mountIntent: shouldRetainMount
        ? {
            blockId: current.task.blockId,
            slotIndex: current.task.slotIndex,
            identityInput: prepared.identityInput
          }
        : null
    };
  }

  private snapshot(
    current: ScheduledPreparation,
    status: 'idle' | FrontstageNativePreparationActiveStage | 'disposed'
  ): FrontstageNativePreparationSnapshot {
    return { ...this.baseSnapshot(current), status };
  }

  private baseSnapshot(
    current: ScheduledPreparation
  ): FrontstageNativePreparationSnapshotBase {
    return {
      blockId: current.task.blockId,
      slotIndex: current.task.slotIndex,
      priority: current.priority,
      generation: current.generation,
      observationContext: current.task.observationContext
    };
  }

  private emit(blockIds: Iterable<string>): void {
    // Reconcile completes the whole batch before consumers read any changed snapshot.
    for (const blockId of blockIds) {
      for (const listener of this.blockListeners.get(blockId) ?? []) listener();
    }
    for (const listener of this.listeners) listener();
  }
}

function sameObservationContext(
  left: FrontstageRuntimeObservationContext | undefined,
  right: FrontstageRuntimeObservationContext | undefined
): boolean {
  return (
    left === right ||
    (left !== undefined &&
      right !== undefined &&
      left.actorId === right.actorId &&
      left.workspaceId === right.workspaceId &&
      left.pageId === right.pageId &&
      left.tabId === right.tabId &&
      left.blockId === right.blockId)
  );
}

function toError(error: unknown): Error {
  return error instanceof Error
    ? error
    : new Error('Native React preparation failed.');
}

type FrontstageBrowserTaskPriority = 'user-visible' | 'background';

async function schedulePreparationTurn(
  priority: FrontstageBrowserTaskPriority,
  signal: AbortSignal
): Promise<void> {
  const browserScheduler = (
    globalThis as typeof globalThis & {
      scheduler?: {
        postTask(
          callback: () => void,
          options: {
            priority: FrontstageBrowserTaskPriority;
            signal: AbortSignal;
          }
        ): Promise<void>;
      };
    }
  ).scheduler;
  if (browserScheduler?.postTask) {
    await browserScheduler.postTask(() => undefined, { priority, signal });
    return;
  }
  await waitForPreparationTurn(0, signal);
}

function isBrowserInputPending(): boolean {
  const nav = globalThis.navigator as
    | (Navigator & {
        scheduling?: { isInputPending?: () => boolean };
      })
    | undefined;
  return nav?.scheduling?.isInputPending?.() === true;
}

function waitForNextAnimationFrame(signal: AbortSignal): Promise<void> {
  if (
    typeof window !== 'undefined' &&
    typeof window.requestAnimationFrame === 'function' &&
    (typeof document === 'undefined' || document.visibilityState === 'visible')
  ) {
    return new Promise((resolve, reject) => {
      if (signal.aborted) {
        reject(
          signal.reason ??
            new DOMException('Preparation aborted.', 'AbortError')
        );
        return;
      }
      const handle = window.requestAnimationFrame(() => {
        signal.removeEventListener('abort', abort);
        resolve();
      });
      signal.addEventListener('abort', abort, { once: true });
      function abort() {
        window.cancelAnimationFrame(handle);
        reject(
          signal.reason ??
            new DOMException('Preparation aborted.', 'AbortError')
        );
      }
    });
  }
  return waitForPreparationTurn(FALLBACK_FRAME_INTERVAL_MS, signal);
}

function waitForPreparationTurn(
  delayMs: number,
  signal: AbortSignal
): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) {
      reject(
        signal.reason ?? new DOMException('Preparation aborted.', 'AbortError')
      );
      return;
    }
    const timer = setTimeout(finish, Math.max(0, delayMs));
    signal.addEventListener('abort', abort, { once: true });
    function finish() {
      signal.removeEventListener('abort', abort);
      resolve();
    }
    function abort() {
      clearTimeout(timer);
      reject(
        signal.reason ?? new DOMException('Preparation aborted.', 'AbortError')
      );
    }
  });
}
