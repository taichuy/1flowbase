const path = require('node:path');

const { backendThresholds } = require('../testing/coverage-thresholds.js');
const {
  BACKEND_CONSISTENCY_GROUPS,
  BACKEND_CI_TEST_SHARDS,
  BACKEND_SHARDS,
} = require('../verify/index.js');

const REPO_BACKEND_SHARD_TARGETS = ['clippy', 'test', 'check'];
const REPO_BACKEND_SHARDS_BY_TARGET = {
  clippy: BACKEND_SHARDS,
  test: BACKEND_CI_TEST_SHARDS,
  check: BACKEND_SHARDS,
};
// These exact ordinary suites execute in the full CI coverage owner instead.
// Keep every explicit test scope available for manual diagnosis.
const COVERAGE_OWNED_TEST_SHARDS = new Set([
  'control-plane',
  ...Array.from({ length: 4 }, (_, index) => `api-server-${index + 1}-of-4`),
]);
// Full acceptance already type-checks these packages with Clippy --all-targets.
// Explicit check scopes remain available for the lighter PR lane and diagnosis.
// Default-feature consistency, seed and image suites already run in package tests.
const REPO_BACKEND_COMPONENT_SCOPES = [
  'repo-backend-static',
  'repo-backend-fmt',
  'repo-backend-history-maintenance',
  ...REPO_BACKEND_SHARD_TARGETS.filter((target) => target !== 'check').flatMap((target) =>
    REPO_BACKEND_SHARDS_BY_TARGET[target]
      .filter((shard) => target !== 'test' || !COVERAGE_OWNED_TEST_SHARDS.has(shard.key))
      .map((shard) => `repo-backend-${target}-${shard.key}`)
  ),
];
const COVERAGE_BACKEND_COMPONENT_SCOPES = backendThresholds.map((entry) => `coverage-backend-${entry.key}`);
const SHADOW_KEYS = ['storage-postgres', 'api-server'];
const mergeScopes = SHADOW_KEYS.map((key) => `coverage-backend-${key}-merge`);
const shardScopes = SHADOW_KEYS.flatMap((key) => Array.from({length:4}, (_, i) => `coverage-backend-${key}-sharded-${i+1}-of-4`));
const BACKEND_CONSISTENCY_COMPONENT_SCOPES = BACKEND_CONSISTENCY_GROUPS
  .map((group) => `backend-consistency-${group}`);
const DEFAULT_AGGREGATE_SCOPES = [
  'repo-tooling',
  'repo-frontend',
  'repo-frontend-react-doctor',
  ...REPO_BACKEND_COMPONENT_SCOPES,
  'coverage-frontend',
  ...COVERAGE_BACKEND_COMPONENT_SCOPES.filter((scope) => scope !== 'coverage-backend-api-server'),
  'coverage-backend-api-server-merge',
  'container-images',
  'ai-gateway-protocol-conformance',
  'foundation-contracts',
];
const VALID_SCOPES = new Set([
  'plugin-composition-2007',
  'ci',
  'repo',
  'repo-tooling',
  'repo-frontend',
  'repo-frontend-pr',
  'repo-frontend-react-doctor',
  'repo-backend',
  'repo-backend-image-llm-vision',
  'repo-backend-official-i18n-seed',
  'backend',
  'backend-consistency',
  'state-protocols',
  'coverage',
  'coverage-frontend',
  'coverage-backend',
  'container-images',
  'release-rollback',
  'provider-conformance',
  ...REPO_BACKEND_COMPONENT_SCOPES,
  ...BACKEND_CI_TEST_SHARDS.map((shard) => `repo-backend-test-${shard.key}`),
  ...BACKEND_SHARDS.map((shard) => `repo-backend-check-${shard.key}`),
  ...COVERAGE_BACKEND_COMPONENT_SCOPES,
  ...shardScopes,
  ...mergeScopes,
  ...BACKEND_CONSISTENCY_COMPONENT_SCOPES,
]);
const PACKED_CLI_ENTRIES = new Set(['container-image-security', 'verify-backend-consistency']);
const OWNER_CLI_ENTRIES = new Set(['coverage-shadow', 'release-rollback-gate']);

function resolveCliEntry(repoRoot, entryName) {
  if (OWNER_CLI_ENTRIES.has(entryName)) {
    return path.join(repoRoot, 'scripts', 'node', entryName, 'cli.js');
  }
  const cliDir = PACKED_CLI_ENTRIES.has(entryName)
    ? path.join('scripts', 'node', 'cli', 'quality')
    : path.join('scripts', 'node');
  return path.join(repoRoot, cliDir, `${entryName}.js`);
}

function buildGateCommand({ repoRoot, scope }) {
  if (!VALID_SCOPES.has(scope)) {
    throw new Error(`Unknown quality gate scope: ${scope}`);
  }

  const command = process.execPath;
  if (scope === 'plugin-composition-2007') {
    return { command, args: [path.join(repoRoot, 'scripts/node/plugin-composition-test-batch/runner.js')], cwd: repoRoot };
  }

  if (scope === 'provider-conformance') {
    return { command, args: [path.join(repoRoot, 'scripts/node/provider-conformance/official-packages.js')], cwd: repoRoot };
  }

  if (scope === 'coverage') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-coverage'), 'all'],
      cwd: repoRoot,
    };
  }

  if (scope === 'coverage-frontend') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-coverage'), 'frontend'],
      cwd: repoRoot,
    };
  }

  if (scope === 'coverage-backend') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-coverage'), 'backend'],
      cwd: repoRoot,
    };
  }

  if (mergeScopes.includes(scope)) {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'coverage-shadow'), 'merge', scope.slice('coverage-backend-'.length, -'-merge'.length), '4'],
      cwd: repoRoot,
    };
  }

  if (scope.startsWith('coverage-backend-')) {
    const shardedMatch = scope.match(/^coverage-backend-(?<key>api-server|storage-postgres)-sharded-(?<index>[1-4])-of-4$/u);
    if (shardedMatch) {
      return {
        command,
        args: [resolveCliEntry(repoRoot, 'coverage-shadow'), 'shard', shardedMatch.groups.key, shardedMatch.groups.index, '4'],
        cwd: repoRoot,
      };
    }
    return {
      command,
      args: [
        resolveCliEntry(repoRoot, 'verify-coverage'),
        'backend',
        scope.replace(/^coverage-backend-/u, ''),
      ],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-tooling') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-repo'), 'tooling'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-frontend') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-repo'), 'frontend'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-frontend-pr') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-repo'), 'frontend-pr'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-frontend-react-doctor') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'react-doctor-gate')],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-backend') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-repo'), 'backend'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-backend-static') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-backend'), 'static'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-backend-fmt') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-backend'), 'fmt'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-backend-image-llm-vision') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-backend'), 'image-llm-vision'],
      cwd: repoRoot,
    };
  }

  if (scope === 'repo-backend-history-maintenance') {
    return { command, args: [resolveCliEntry(repoRoot, 'verify-backend'), 'history-maintenance'], cwd: repoRoot };
  }

  if (scope === 'repo-backend-official-i18n-seed') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-backend'), 'official-i18n-seed'],
      cwd: repoRoot,
    };
  }

  if (scope === 'container-images') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'container-image-security')],
      cwd: repoRoot,
    };
  }

  if (scope === 'release-rollback') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'release-rollback-gate')],
      cwd: repoRoot,
    };
  }

  if (scope === 'state-protocols') {
    return {
      command,
      args: [resolveCliEntry(repoRoot, 'verify-state-protocols'), '--skip-live-acp'],
      cwd: repoRoot,
    };
  }

  if (scope.startsWith('backend-consistency-')) {
    return {
      command,
      args: [
        resolveCliEntry(repoRoot, 'verify-backend-consistency'),
        scope.replace(/^backend-consistency-/u, ''),
      ],
      cwd: repoRoot,
    };
  }

  for (const target of REPO_BACKEND_SHARD_TARGETS) {
    for (const shard of REPO_BACKEND_SHARDS_BY_TARGET[target]) {
      if (scope === `repo-backend-${target}-${shard.key}`) {
        return {
          command,
          args: [resolveCliEntry(repoRoot, 'verify-backend'), target, shard.key],
          cwd: repoRoot,
        };
      }
    }
  }

  return {
    command,
    args: [resolveCliEntry(repoRoot, `verify-${scope}`)],
    cwd: repoRoot,
  };
}

module.exports = {
  BACKEND_CONSISTENCY_COMPONENT_SCOPES,
  buildGateCommand,
  COVERAGE_BACKEND_COMPONENT_SCOPES,
  DEFAULT_AGGREGATE_SCOPES,
  REPO_BACKEND_COMPONENT_SCOPES,
};
