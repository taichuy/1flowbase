import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import {
  mkdir,
  readdir,
  readFile,
  rename,
  rm,
  stat,
  utimes,
  writeFile
} from 'node:fs/promises';
import { availableParallelism } from 'node:os';
import { resolve } from 'node:path';
import { promisify } from 'node:util';
import { Worker } from 'node:worker_threads';
import { brotliCompress, constants, gzip } from 'node:zlib';
import type { Plugin } from 'vite';

const compressGzip = promisify(gzip);
const compressBrotli = promisify(brotliCompress);
const compressibleFile = /\.(?:js|mjs|css|html|svg|json|wasm)$/u;
const WORKER_FILE_THRESHOLD = 20;

const WORKER_SOURCE = `
const { parentPort } = require('node:worker_threads');
const { brotliCompressSync, constants, gzipSync } = require('node:zlib');
const brotliParams = {
  params: {
    [constants.BROTLI_PARAM_QUALITY]: 11,
    [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_TEXT
  }
};
parentPort.on('message', ({ id, bytes }) => {
  try {
    const buf = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const gz = gzipSync(buf, { level: 9 });
    const br = brotliCompressSync(buf, brotliParams);
    parentPort.postMessage({
      id,
      gz: gz.length < buf.length ? gz : null,
      br: br.length < buf.length ? br : null
    });
  } catch (err) {
    parentPort.postMessage({ id, error: err && err.message ? err.message : String(err) });
  }
});
`;

type CompressedPair = {
  gz: Buffer | null;
  br: Buffer | null;
};

async function collectCompressibleFiles(directory: string): Promise<string[]> {
  const entries = await readdir(directory, { withFileTypes: true });
  entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  const files: string[] = [];
  for (const entry of entries) {
    const fullPath = resolve(directory, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await collectCompressibleFiles(fullPath)));
    } else if (entry.isFile() && compressibleFile.test(entry.name)) {
      files.push(fullPath);
    }
  }
  return files;
}

function resolveCompressionCacheDir(outputDir: string): string | null {
  const candidateNodeModules = resolve(outputDir, '..', 'node_modules');
  if (!existsSync(candidateNodeModules)) return null;
  return resolve(candidateNodeModules, '.cache', '1flowbase-static-compression-v1');
}

async function readCachedPair(
  cacheDir: string,
  digest: string
): Promise<CompressedPair | null> {
  const metaPath = resolve(cacheDir, `${digest}.meta.json`);
  if (!existsSync(metaPath)) return null;
  try {
    const meta = JSON.parse(await readFile(metaPath, 'utf8')) as {
      gz: boolean;
      br: boolean;
    };
    const gz = meta.gz
      ? await readFile(resolve(cacheDir, `${digest}.gz`))
      : null;
    const br = meta.br
      ? await readFile(resolve(cacheDir, `${digest}.br`))
      : null;
    return { gz, br };
  } catch {
    return null;
  }
}

async function writeCachedPair(
  cacheDir: string,
  digest: string,
  pair: CompressedPair
): Promise<void> {
  try {
    const suffix = `${process.pid}.${Math.random().toString(36).slice(2)}`;
    if (pair.gz) {
      const tmpGz = resolve(cacheDir, `${digest}.gz.${suffix}.tmp`);
      await writeFile(tmpGz, pair.gz);
      await rename(tmpGz, resolve(cacheDir, `${digest}.gz`));
    }
    if (pair.br) {
      const tmpBr = resolve(cacheDir, `${digest}.br.${suffix}.tmp`);
      await writeFile(tmpBr, pair.br);
      await rename(tmpBr, resolve(cacheDir, `${digest}.br`));
    }
    const tmpMeta = resolve(cacheDir, `${digest}.meta.${suffix}.tmp`);
    await writeFile(
      tmpMeta,
      JSON.stringify({ gz: pair.gz !== null, br: pair.br !== null }),
      'utf8'
    );
    await rename(tmpMeta, resolve(cacheDir, `${digest}.meta.json`));
  } catch {
    // Best-effort cache write.
  }
}

async function compressInProcess(bytes: Buffer): Promise<CompressedPair> {
  const [gz, br] = await Promise.all([
    compressGzip(bytes, { level: 9 }),
    compressBrotli(bytes, {
      params: {
        [constants.BROTLI_PARAM_QUALITY]: 11,
        [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_TEXT
      }
    })
  ]);
  return {
    gz: gz.length < bytes.length ? gz : null,
    br: br.length < bytes.length ? br : null
  };
}

function createWorkerPool(size: number) {
  const workers: Worker[] = [];
  let nextId = 0;
  let closed = false;
  const inflight = new Map<
    number,
    { resolve: (pair: CompressedPair) => void; reject: (err: Error) => void }
  >();
  function createWorker() {
    const worker = new Worker(WORKER_SOURCE, { eval: true });
    worker.on(
      'message',
      (msg: {
        id: number;
        gz?: Uint8Array | null;
        br?: Uint8Array | null;
        error?: string;
      }) => {
        const pending = inflight.get(msg.id);
        if (!pending) return;
        inflight.delete(msg.id);
        if (msg.error) {
          pending.reject(new Error(msg.error));
          return;
        }
        pending.resolve({
          gz: msg.gz ? Buffer.from(msg.gz) : null,
          br: msg.br ? Buffer.from(msg.br) : null
        });
      }
    );
    worker.on('error', (err) => {
      for (const [, pending] of inflight) pending.reject(err);
      inflight.clear();
    });
    return worker;
  }
  return {
    compress(bytes: Buffer): Promise<CompressedPair> {
      return new Promise((resolvePair, rejectPair) => {
        // A sibling read can finish after Promise.all rejected and disposal began.
        if (closed) throw new Error('Compression worker pool is closed.');
        const slot = nextId % size;
        const worker = (workers[slot] ??= createWorker());
        const id = ++nextId;
        inflight.set(id, { resolve: resolvePair, reject: rejectPair });
        worker.postMessage({ id, bytes });
      });
    },
    async dispose() {
      closed = true;
      await Promise.all(workers.map((worker) => worker.terminate()));
    }
  };
}

async function emitSidecars(
  file: string,
  atimeSec: number,
  mtimeSec: number,
  pair: CompressedPair | null
): Promise<void> {
  for (const encoding of ['gz', 'br'] as const) {
    const sidecar = `${file}.${encoding}`;
    const compressed = pair?.[encoding] ?? null;
    if (!compressed) {
      await rm(sidecar, { force: true });
      continue;
    }
    await writeFile(sidecar, compressed);
    // gzip_static uses the sidecar's mtime for validators, not the original's.
    await utimes(sidecar, atimeSec, mtimeSec);
  }
}

async function compressDirectory(directory: string): Promise<void> {
  const files = await collectCompressibleFiles(directory);
  if (files.length === 0) return;

  const cacheDir = resolveCompressionCacheDir(directory);
  if (cacheDir) {
    await mkdir(cacheDir, { recursive: true });
  }

  const concurrency = Math.max(1, Math.min(availableParallelism(), 12));
  const pool =
    files.length >= WORKER_FILE_THRESHOLD ? createWorkerPool(concurrency) : null;

  try {
    let index = 0;
    const workerCount = Math.min(files.length, concurrency * 2);
    await Promise.all(
      Array.from({ length: workerCount }, async () => {
        while (index < files.length) {
          const current = index;
          index += 1;
          const file = files[current]!;
          const original = await stat(file);
          const atimeSec = original.atimeMs / 1000;
          const mtimeSec = original.mtimeMs / 1000;
          if (original.size < 512) {
            await emitSidecars(file, atimeSec, mtimeSec, null);
            continue;
          }
          const bytes = await readFile(file);
          const digest = cacheDir
            ? createHash('sha256').update(bytes).digest('hex')
            : null;
          let pair =
            cacheDir && digest ? await readCachedPair(cacheDir, digest) : null;
          if (!pair) {
            pair = pool
              ? await pool.compress(bytes)
              : await compressInProcess(bytes);
            if (cacheDir && digest) {
              await writeCachedPair(cacheDir, digest, pair);
            }
          }
          await emitSidecars(file, atimeSec, mtimeSec, pair);
        }
      })
    );
  } finally {
    await pool?.dispose();
  }
}

/**
 * Compress final disk bytes, including publicDir copies and late HTML/manifests.
 * Register after other post writeBundle writers; no writer may change originals
 * afterwards (including closeBundle). Sidecars are not part of the module graph.
 * The host decides which encodings it can serve; this does not enable Brotli.
 */
export function staticAssetCompressionPlugin(): Plugin {
  return {
    name: '1flowbase-static-asset-compression',
    apply: 'build',
    enforce: 'post',
    writeBundle: {
      order: 'post',
      sequential: true,
      async handler(options) {
        if (!options.dir) {
          this.error('Static asset compression requires an output directory.');
        }
        await compressDirectory(resolve(options.dir));
      }
    }
  };
}
