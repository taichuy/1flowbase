import type {
  BlockSourceDeclarationLoader,
  BlockSourceExtraLib
} from '../../../../../shared/code-block/extra-lib';
import { declarationImportSources } from './imports';

export interface NativeDeclarationIndex {
  version: 1;
  roots: Record<string, readonly string[]>;
  resources: Record<string, string>;
}

const IMMUTABLE_DECLARATION_RESOURCE_RE =
  /(?:^|\/)assets\/native-declarations\/[a-f0-9]{64}\.json$/u;

function isImmutableDeclarationResourceUrl(url: string): boolean {
  const pathname = url.split('?')[0] ?? '';
  return IMMUTABLE_DECLARATION_RESOURCE_RE.test(pathname);
}

type ResourceFlights = Map<string, Promise<readonly BlockSourceExtraLib[]>>;
// Plugin projections differ in local declarations, not in immutable index files.
const sharedResources = new WeakMap<NativeDeclarationIndex, ResourceFlights>();

export function createNativeDeclarationLoader(
  index: NativeDeclarationIndex,
  frontendDeclarations: readonly BlockSourceExtraLib[],
  fetchResource: (
    url: string
  ) => Promise<readonly BlockSourceExtraLib[]> = fetchDeclaration
): BlockSourceDeclarationLoader {
  const flights: ResourceFlights = new Map();
  const shared =
    sharedResources.get(index) ??
    new Map<string, Promise<readonly BlockSourceExtraLib[]>>();
  if (fetchResource === fetchDeclaration) sharedResources.set(index, shared);
  const frontend = new Map(
    frontendDeclarations.map((file) => [file.source, file])
  );
  const fetchOnce = (id: string) => {
    const url = index.resources[id];
    if (!url) throw new Error(`Missing declaration resource ${id}`);
    const cache =
      fetchResource === fetchDeclaration &&
      isImmutableDeclarationResourceUrl(url)
        ? shared
        : flights;
    let flight = cache.get(url);
    if (!flight) {
      flight = fetchResource(url);
      cache.set(url, flight);
      const attempt = flight;
      void attempt.catch(() => {
        if (cache.get(url) === attempt) cache.delete(url);
      });
    }
    return flight;
  };
  async function loadSources(sources: readonly string[]) {
    const pending = [...sources];
    const visited = new Set<string>();
    const local: BlockSourceExtraLib[] = [];
    const resources = new Set<string>();
    while (pending.length) {
      const source = pending.pop()!;
      if (visited.has(source)) continue;
      visited.add(source);
      const declaration = frontend.get(source);
      if (declaration) {
        local.push(declaration);
        pending.push(...declarationImportSources(declaration.content));
      }
      const rootResources = Object.hasOwn(index.roots, source)
        ? index.roots[source]
        : [];
      for (const id of rootResources ?? []) resources.add(id);
    }
    // No global background queue: current-source demand starts immediately and
    // shares only the exact resource flights already needed by another action.
    const loaded = await Promise.all([...resources].map(fetchOnce));
    return [
      ...new Map(
        [...local, ...loaded.flat()].map((file) => [file.filePath, file])
      ).values()
    ];
  }
  return {
    loadForSource: (source) =>
      loadSources([
        'react',
        'react/jsx-runtime',
        ...declarationImportSources(source)
      ]),
    loadAll: () =>
      loadSources([...Object.keys(index.roots), ...frontend.keys()])
  };
}

async function fetchDeclaration(
  url: string
): Promise<readonly BlockSourceExtraLib[]> {
  const response = isImmutableDeclarationResourceUrl(url)
    ? await fetch(url, { cache: 'force-cache' })
    : await fetch(url);
  if (!response.ok)
    throw new Error(`Declaration resource failed (${response.status})`);
  return response.json();
}
