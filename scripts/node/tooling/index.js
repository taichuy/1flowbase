#!/usr/bin/env node

const path = require("node:path");

const {
  getRepoRoot,
  runCommandSequence,
} = require("../testing/warning-capture.js");
const { resolveNodeBinaryFromPath } = require("../testing/node-runtime.js");

// The help text and dispatcher share one registry. Load only the requested owner.
const argvOnly = run => argv => run(argv);
const commands = {
  "api-debug": deps => argvOnly(deps.runApiDebugImpl || require("../api-debug/core.js").main),
  "capacity-report": deps => deps.runCapacityReportImpl || require("../capacity-report/core.js").main,
  "data-contracts": () => require("../capacity-report/data-contracts.js").main,
  "check-rust-backend": deps => deps.runCheckRustBackendImpl || require("../check-rust-backend/core.js").main,
  "check-style-boundary": deps => argvOnly(deps.runCheckStyleBoundaryImpl || require("../check-style-boundary/core.js").main),
  "claude-skill-sync": deps => argvOnly(deps.runClaudeSkillSyncImpl || require("../claude-skill-sync/core.js").main),
  "dev-experience": deps => deps.runDevExperienceImpl || require("../dev-experience/core.js").main,
  "foundation-contracts": deps => deps.runFoundationContractsImpl || require("../foundation-contracts/core.js").main,
  "frontstage-governance-hygiene": deps => deps.runFrontstageGovernanceHygieneImpl || require("../frontstage-governance-hygiene/core.js").main,
  "gate-router": deps => deps.runGateRouterImpl || require("../gate-router/core.js").main,
  "growth-table-report": deps => deps.runGrowthTableReportImpl || require("../growth-table-report/core.js").main,
  "hotspot-review": deps => deps.runHotspotReviewImpl || require("../hotspot-review/core.js").main,
  "i18n-hygiene": deps => deps.runI18nHygieneImpl || require("../i18n-hygiene/core.js").main,
  "log-query-contract-report": deps => deps.runLogQueryContractReportImpl || require("../log-query-contract-report/core.js").main,
  "mock-ui-sync": deps => argvOnly(deps.runMockUiSyncImpl || require("../mock-ui-sync/core.js").main),
  "page-debug": deps => argvOnly(deps.runPageDebugImpl || require("../page-debug/core.js").main),
  "pagination-hygiene": deps => deps.runPaginationHygieneImpl || require("../pagination-hygiene/core.js").main,
  "raw-jsonb-report": deps => deps.runRawJsonbReportImpl || require("../raw-jsonb-report/core.js").main,
  "rebuild-run-log-projection": deps => deps.runRebuildRunLogProjectionImpl || require("../rebuild-run-log-projection/core.js").main,
  "repo-hygiene": deps => deps.runRepoHygieneImpl || require("../repo-hygiene/core.js").main,
  "runtime-gate": deps => deps.runRuntimeGateImpl || runRuntimeGate,
  "schema-hygiene": deps => deps.runSchemaHygieneImpl || require("../schema-hygiene/core.js").main,
  "security-risk": deps => deps.runSecurityRiskImpl || require("../security-risk/core.js").main,
  "settings-registry": deps => deps.runSettingsRegistryImpl || require("../settings-registry/core.js").main,
  "vite-lazy-deps-gate": deps => deps.runViteLazyDepsGateImpl || require("../vite-lazy-deps-gate/core.js").main,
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

  return resolveToolingCommand(options.command, deps)(options.rest, deps);
}

function resolveToolingCommand(command, deps = {}) {
  if (!Object.hasOwn(commands, command)) {
    throw new Error(`Unknown tooling command: ${command}`);
  }
  return commands[command](deps);
}

module.exports = {
  buildRuntimeGateCommand,
  main,
  parseToolingCliArgs,
  resolveToolingCommand,
  runRuntimeGate,
};
