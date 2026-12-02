#!/usr/bin/env node

const path = require("node:path");

const {
  getRepoRoot,
  runCommandSequence,
} = require("../testing/warning-capture.js");
const { resolveNodeBinaryFromPath } = require("../testing/node-runtime.js");

// The help text and dispatcher share one registry. Load only the requested owner.
const commands = {
  "api-debug": (argv, deps) =>
    (deps.runApiDebugImpl || require("../api-debug/core.js").main)(argv),
  "capacity-report": (argv, deps) =>
    (deps.runCapacityReportImpl || require("../capacity-report/core.js").main)(argv, deps),
  "data-contracts": (argv, deps) =>
    require("../capacity-report/data-contracts.js").main(argv, deps),
  "check-rust-backend": (argv, deps) =>
    (deps.runCheckRustBackendImpl || require("../check-rust-backend/core.js").main)(argv, deps),
  "check-style-boundary": (argv, deps) =>
    (deps.runCheckStyleBoundaryImpl || require("../check-style-boundary/core.js").main)(argv),
  "claude-skill-sync": (argv, deps) =>
    (deps.runClaudeSkillSyncImpl || require("../claude-skill-sync/core.js").main)(argv),
  "dev-experience": (argv, deps) =>
    (deps.runDevExperienceImpl || require("../dev-experience/core.js").main)(argv, deps),
  "foundation-contracts": (argv, deps) =>
    (deps.runFoundationContractsImpl || require("../foundation-contracts/core.js").main)(argv, deps),
  "frontstage-governance-hygiene": (argv, deps) =>
    (deps.runFrontstageGovernanceHygieneImpl || require("../frontstage-governance-hygiene/core.js").main)(argv, deps),
  "gate-router": (argv, deps) =>
    (deps.runGateRouterImpl || require("../gate-router/core.js").main)(argv, deps),
  "growth-table-report": (argv, deps) =>
    (deps.runGrowthTableReportImpl || require("../growth-table-report/core.js").main)(argv, deps),
  "hotspot-review": (argv, deps) =>
    (deps.runHotspotReviewImpl || require("../hotspot-review/core.js").main)(argv, deps),
  "i18n-hygiene": (argv, deps) =>
    (deps.runI18nHygieneImpl || require("../i18n-hygiene/core.js").main)(argv, deps),
  "log-query-contract-report": (argv, deps) =>
    (deps.runLogQueryContractReportImpl || require("../log-query-contract-report/core.js").main)(argv, deps),
  "mock-ui-sync": (argv, deps) =>
    (deps.runMockUiSyncImpl || require("../mock-ui-sync/core.js").main)(argv),
  "page-debug": (argv, deps) =>
    (deps.runPageDebugImpl || require("../page-debug/core.js").main)(argv),
  "pagination-hygiene": (argv, deps) =>
    (deps.runPaginationHygieneImpl || require("../pagination-hygiene/core.js").main)(argv, deps),
  "raw-jsonb-report": (argv, deps) =>
    (deps.runRawJsonbReportImpl || require("../raw-jsonb-report/core.js").main)(argv, deps),
  "rebuild-run-log-projection": (argv, deps) =>
    (deps.runRebuildRunLogProjectionImpl || require("../rebuild-run-log-projection/core.js").main)(argv, deps),
  "repo-hygiene": (argv, deps) =>
    (deps.runRepoHygieneImpl || require("../repo-hygiene/core.js").main)(argv, deps),
  "runtime-gate": (argv, deps) =>
    (deps.runRuntimeGateImpl || runRuntimeGate)(argv, deps),
  "schema-hygiene": (argv, deps) =>
    (deps.runSchemaHygieneImpl || require("../schema-hygiene/core.js").main)(argv, deps),
  "security-risk": (argv, deps) =>
    (deps.runSecurityRiskImpl || require("../security-risk/core.js").main)(argv, deps),
  "settings-registry": (argv, deps) =>
    (deps.runSettingsRegistryImpl || require("../settings-registry/core.js").main)(argv, deps),
  "vite-lazy-deps-gate": (argv, deps) =>
    (deps.runViteLazyDepsGateImpl || require("../vite-lazy-deps-gate/core.js").main)(argv, deps),
};

function resolveScriptsNodeEntry(repoRoot, entryName) {
  return path.join(repoRoot, "scripts", "node", entryName);
}

function resolveScriptsNodeCliEntry(repoRoot, entryName) {
  return `${resolveScriptsNodeEntry(repoRoot, entryName)}.js`;
}

function buildRuntimeGateCommand({ argv, repoRoot, env = process.env }) {
  return {
    label: "runtime-page-debug",
    command: resolveNodeBinaryFromPath(env),
    args: [
      resolveScriptsNodeCliEntry(repoRoot, "tooling"),
      "page-debug",
      ...argv,
    ],
    cwd: repoRoot,
  };
}

function usageRuntimeGate(writeStdout = (text) => process.stdout.write(text)) {
  writeStdout(
    "Usage: node scripts/node/cli/runtime-gate.js <page-debug args>\n",
  );
}

function runRuntimeGate(argv = [], deps = {}) {
  if (argv.length === 0 || argv.includes("-h") || argv.includes("--help")) {
    usageRuntimeGate(deps.writeStdout);
    return 0;
  }

  const repoRoot = deps.repoRoot || getRepoRoot();

  return runCommandSequence({
    repoRoot,
    env: deps.env || process.env,
    scope: "runtime-gate",
    commands: [
      buildRuntimeGateCommand({ argv, repoRoot, env: deps.env || process.env }),
    ],
    spawnSyncImpl: deps.spawnSyncImpl,
    writeStdout: deps.writeStdout,
    writeStderr: deps.writeStderr,
  });
}

function parseToolingCliArgs(argv) {
  if (argv.length === 0 || argv[0] === "-h" || argv[0] === "--help") {
    return {
      help: true,
      command: null,
      rest: [],
    };
  }

  const [command, ...rest] = argv;
  return {
    help: false,
    command,
    rest,
  };
}

function usage(writeStdout = (text) => process.stdout.write(text)) {
  writeStdout(
    `Usage: node scripts/node/tooling <${Object.keys(commands).join("|")}> [args]\n`,
  );
}

async function main(argv = [], deps = {}) {
  const options = parseToolingCliArgs(argv);

  if (options.help) {
    usage(deps.writeStdout);
    return 0;
  }

  if (!Object.hasOwn(commands, options.command)) {
    throw new Error(`Unknown tooling command: ${options.command}`);
  }
  return commands[options.command](options.rest, deps);
}

module.exports = {
  buildRuntimeGateCommand,
  main,
  parseToolingCliArgs,
  runRuntimeGate,
};
