const test = require("node:test");
const assert = require("node:assert/strict");

const { main } = require("../index.js");

for (const [command, owner, ...args] of [
  ["runtime-gate", "runRuntimeGateImpl", "snapshot", "/settings"],
  ["check-style-boundary", "runCheckStyleBoundaryImpl", "all-pages"],
  ["api-debug", "runApiDebugImpl", "GET", "/api/console/me"],
  ["check-rust-backend", "runCheckRustBackendImpl"],
  ["hotspot-review", "runHotspotReviewImpl", "--since", "1 day ago"],
  ["growth-table-report", "runGrowthTableReportImpl", "--max-evidence", "2"],
  ["raw-jsonb-report", "runRawJsonbReportImpl", "--max-evidence", "2"],
  ["log-query-contract-report", "runLogQueryContractReportImpl"],
  ["capacity-report", "runCapacityReportImpl", "--inspection-input", "tmp/capacity.json"],
  ["repo-hygiene", "runRepoHygieneImpl", "--max-findings", "10"],
  ["frontstage-governance-hygiene", "runFrontstageGovernanceHygieneImpl", "--max-findings", "10"],
  ["foundation-contracts", "runFoundationContractsImpl", "plan", "--foundation", "all"],
  ["i18n-hygiene", "runI18nHygieneImpl", "--max-findings", "10"],
  ["schema-hygiene", "runSchemaHygieneImpl", "--max-findings", "10"],
  ["security-risk", "runSecurityRiskImpl", "origin/latest"],
  ["vite-lazy-deps-gate", "runViteLazyDepsGateImpl", "--smoke"],
  ["dev-experience", "runDevExperienceImpl", "--smoke"],
  ["gate-router", "runGateRouterImpl", "--staged"],
  ["claude-skill-sync", "runClaudeSkillSyncImpl", "--help"],
]) {
  test(`tooling forwards ${command} arguments and owner exit status`, async () => {
    const result = await main([command, ...args], {
      [owner](argv) {
        assert.deepEqual(argv, args);
        return 7;
      },
    });
    assert.equal(result, 7);
  });
}

test("tooling index rejects the retired console route registry gate", async () => {
  await assert.rejects(
    () => main(["console-route-registry-hygiene", "--max-findings", "10"]),
    /Unknown tooling command: console-route-registry-hygiene/u,
  );
});

test("tooling index rejects unknown subcommands", async () => {
  await assert.rejects(
    () => main(["unknown"]),
    /Unknown tooling command: unknown/u,
  );
});

test("gate planning does not initialize unrelated command owners", () => {
  const { execFileSync } = require("node:child_process");
  // Use a fresh process: other tests legitimately load multiple commands.
  execFileSync(process.execPath, ["-e", `
    (async () => {
      const { main } = require(${JSON.stringify(require.resolve("../index.js"))});
      await main(['gate-router', '--help'], {writeStdout() {}});
      if (require.cache[${JSON.stringify(require.resolve("../../page-debug/core.js"))}]) {
        throw new Error('planner loaded the browser debugger');
      }
    })();
  `]);
});

test("every advertised command loads its real owner in the tooling gate", async () => {
  const { resolveToolingCommand } = require("../index.js");
  let help;
  await main(["--help"], { writeStdout(text) { help = text; } });
  assert.match(help, /Usage:/u);
  assert.doesNotMatch(help, /console-route-registry-hygiene/u);
  for (const command of help.match(/<([^>]+)>/u)[1].split("|")) {
    assert.equal(typeof resolveToolingCommand(command), "function", command);
  }
});
