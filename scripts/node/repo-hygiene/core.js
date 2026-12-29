const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const { inspect: inspectPluginBoundary } = require("../verify/plugin-hygiene.js");
const OUTPUT_ROOT = path.join("tmp", "test-governance");
const REPORT_FILE = "repo-hygiene.json";
const TRACKED_WARNINGS_FILE = path.join(
  "scripts",
  "node",
  "repo-hygiene",
  "tracked-warnings.json",
);
const DEFAULT_MAX_FINDINGS = 400;
const ROOT_ENTRIES = [
  "api",
  "web",
  "scripts",
  "docker",
  ".github",
  "AGENTS.md",
  "test_dir.txt",
];
const SOURCE_EXTENSIONS = new Set([
  ".css",
  ".js",
  ".json",
  ".md",
  ".rs",
  ".ts",
  ".tsx",
  ".yml",
  ".yaml",
]);
const CODE_EXTENSIONS = new Set([".css", ".js", ".rs", ".ts", ".tsx"]);
const SKIPPED_DIRS = new Set([
  ".git",
  "coverage",
  "dist",
  "node_modules",
  "target",
  "tmp",
]);
const SKIPPED_FILES = new Set(["api/Cargo.lock", "web/pnpm-lock.yaml"]);
const DEBT_MARKER_PATTERN =
  /\b(?:TODO|FIXME|HACK)\b|@deprecated\b/iu;
const FIELD_CONTRACT_COMPAT_MARKER_TEXT = /@field-contract-compat\b/u;
const BENIGN_MARKER_PATTERNS = [
  /\bdeprecated:\s*false\b/u,
  /\bdeprecated:\s*bool\b/u,
  /\bdeprecated:\s*boolean\b/u,
  /\bcompat-data\b/u,
  FIELD_CONTRACT_COMPAT_MARKER_TEXT,
];
const FOCUSED_TEST_PATTERN = /\b(?:describe|it|test)\.only\s*\(/u;
const SKIPPED_TEST_PATTERN =
  /\b(?:describe|it|test)\.(?:skip|todo)\s*\(|\bx(?:describe|it)\s*\(/u;
const WEAK_ASSERTION_PATTERN = /\.(?:toBeTruthy|toBeDefined)\s*\(/u;
const TEST_TITLE_PATTERN =
  /\b(?:it|test)\s*\(\s*(['"`])([^'"`\n]+)\1/gu;
const INLINE_TEST_TITLE_PATTERN =
  /^\s*(?:it|test)\s*\(\s*(['"`])([^'"`\n]+)\1/u;
const TEST_PATH_PATTERN = /(?:^|\/)(?:_tests|tests)\//u;
const LOCAL_ENV_ARTIFACT_PATTERN =
  /(?:^|\/)(?![^/]+\.env\.example$|[^/]+\.env\.template$)[^/]+\.env$/u;
const BUILD_ARTIFACT_PATTERN = /(?:^|\/)[^/]+\.tsbuildinfo$/u;
const ROOT_SCRATCH_ARTIFACT_PATTERN = /^[^/]*(?:test|tmp|scratch)[^/]*\.txt$/iu;
const INSTALLED_PLUGIN_COPY_PATTERN = /^api\/plugins\/installed\//u;
const VENDORED_RUST_SOURCE_PATTERN = /^api\/vendor\//u;
const JSX_KEY_TEMPLATE_PATTERN = /\bkey\s*=\s*\{\s*`[^`]*`\s*\}/u;
const JSX_KEY_MUTABLE_MEMBER_PATTERN =
  /\$\{\s*(?:entry|field|item|output|row|variable)\s*\.\s*(?:key|label|name|title|value)\b/u;
const JSX_KEY_POSITION_PATTERN =
  /\$\{\s*(?:blockIndex|fieldIndex|index|itemIndex|pathLabel|rowIndex)\b/u;
const REQWEST_CLIENT_CONSTRUCTOR_PATTERN =
  /\b(?:reqwest::)?Client::(?:new|builder)\s*\(/u;
const OUTBOUND_HTTP_CLIENT_OWNER_ALLOWLIST = new Map([
  [
    "api/crates/api/kernel/src/host/network/network_egress_client.rs",
    "Host-owned route resolution, proxy construction, and direct fallback boundary",
  ],
  [
    "api/crates/api/kernel/src/catalog_sources/official_extension_catalog/artifact_download.rs",
    "GitHub official-source implementation already resolves Network Center routes",
  ],
  [
    "api/crates/api/mcp/src/routes/settings/mcp_management/upstream_client.rs",
    "Third-party MCP endpoints require DNS pinning and SSRF enforcement before connection",
  ],
  [
    "api/crates/storage/object/src/drivers/rustfs.rs",
    "Object-storage S3 driver boundary owns dedicated endpoint/TLS HTTP transport client",
  ],
  [
    "api/crates/orchestration-runtime/src/execution_engine/http_request.rs",
    "Workflow HTTP request node owns shared direct-egress fallback clients and opt-in TLS verification override when Network Egress resolves to direct",
  ],
]);

function getRepoRoot() {
  return path.resolve(__dirname, "..", "..", "..");
}

function normalizePath(filePath) {
  return filePath.split(path.sep).join("/");
}

function isSkippedDirectory(entryName) {
  return SKIPPED_DIRS.has(entryName);
}

function isPermissionDeniedError(error) {
  return error && (error.code === "EACCES" || error.code === "EPERM");
}

function shouldScanFile(relativePath) {
  if (SKIPPED_FILES.has(relativePath) || VENDORED_RUST_SOURCE_PATTERN.test(relativePath)) {
    return false;
  }

  if (
    LOCAL_ENV_ARTIFACT_PATTERN.test(relativePath) ||
    BUILD_ARTIFACT_PATTERN.test(relativePath) ||
    ROOT_SCRATCH_ARTIFACT_PATTERN.test(relativePath)
  ) {
    return true;
  }

  return SOURCE_EXTENSIONS.has(path.extname(relativePath));
}

function isCodeFile(relativePath) {
  return CODE_EXTENSIONS.has(path.extname(relativePath));
}

function isTestPath(relativePath) {
  return (
    TEST_PATH_PATTERN.test(relativePath) ||
    /(?:^|[./-])(?:test|spec)\.[jt]sx?$/u.test(relativePath)
  );
}

function isRustTestSourcePath(relativePath) {
  return (
    isTestPath(relativePath) ||
    /(?:^|\/|)(?:benches\/|_?tests\.rs$)/u.test(relativePath) ||
    /^api\/crates\/(?:api-test-selection|control-plane-postgres-tests|control-plane-test-support|postgres-test-support)\//u.test(
      relativePath,
    )
  );
}

function isProductionApiRustSource(relativePath) {
  return (
    path.extname(relativePath) === ".rs" &&
    (relativePath.startsWith("api/apps/") ||
      relativePath.startsWith("api/crates/")) &&
    !isRustTestSourcePath(relativePath)
  );
}

function walkFiles(rootPath, collected = []) {
  if (!fs.existsSync(rootPath)) {
    return collected;
  }

  let stat;
  try {
    stat = fs.statSync(rootPath);
  } catch (error) {
    if (isPermissionDeniedError(error)) {
      return collected;
    }
    throw error;
  }

  if (stat.isFile()) {
    collected.push(rootPath);
    return collected;
  }

  let entries;
  try {
    entries = fs.readdirSync(rootPath, { withFileTypes: true });
  } catch (error) {
    if (isPermissionDeniedError(error)) {
      return collected;
    }
    throw error;
  }

  for (const entry of entries) {
    if (entry.isDirectory() && isSkippedDirectory(entry.name)) {
      continue;
    }

    const absolutePath = path.join(rootPath, entry.name);
    if (entry.isDirectory()) {
      walkFiles(absolutePath, collected);
      continue;
    }

    if (entry.isFile()) {
      collected.push(absolutePath);
    }
  }

  return collected;
}

function collectSourceFiles(repoRoot) {
  return ROOT_ENTRIES.flatMap((entry) => walkFiles(path.join(repoRoot, entry)))
    .map((absolutePath) => ({
      absolutePath,
      relativePath: normalizePath(path.relative(repoRoot, absolutePath)),
    }))
    .filter(({ relativePath }) => shouldScanFile(relativePath))
    .sort((left, right) => left.relativePath.localeCompare(right.relativePath));
}

function createFinding({
  severity = "warning",
  rule,
  file,
  line = null,
  message,
  snippet = "",
}) {
  return {
    severity,
    rule,
    file,
    line,
    message,
    snippet: snippet.trim(),
  };
}

function loadTrackedWarnings(repoRoot) {
  const absolutePath = path.join(repoRoot, TRACKED_WARNINGS_FILE);
  if (!fs.existsSync(absolutePath)) {
    return [];
  }

  const parsed = JSON.parse(fs.readFileSync(absolutePath, "utf8"));
  if (!Array.isArray(parsed)) {
    throw new Error(`${TRACKED_WARNINGS_FILE} must contain an array`);
  }

  return parsed.map((entry) => {
    if (
      !entry ||
      typeof entry.rule !== "string" ||
      typeof entry.file !== "string" ||
      typeof entry.issue !== "string" ||
      typeof entry.reason !== "string"
    ) {
      throw new Error(
        `${TRACKED_WARNINGS_FILE} entries require rule, file, issue and reason`,
      );
    }

    return {
      rule: entry.rule,
      file: normalizePath(entry.file),
      issue: entry.issue,
      reason: entry.reason,
    };
  });
}

function partitionTrackedWarnings(findings, trackedWarnings) {
  const active = [];
  const suppressed = [];

  for (const finding of findings) {
    const tracked = trackedWarnings.find(
      (entry) =>
        finding.severity === "warning" &&
        entry.rule === finding.rule &&
        entry.file === finding.file,
    );

    if (!tracked) {
      active.push(finding);
      continue;
    }

    suppressed.push({
      ...finding,
      issue: tracked.issue,
      reason: tracked.reason,
    });
  }

  return { active, suppressed };
}

function isBenignMarkerLine(line) {
  return BENIGN_MARKER_PATTERNS.some((pattern) => pattern.test(line));
}

function stripStringLiterals(line) {
  return line
    .replace(/'([^'\\]|\\.)*'/gu, "''")
    .replace(/"([^"\\]|\\.)*"/gu, '""')
    .replace(/`([^`\\]|\\.)*`/gu, "``");
}

function getLineCommentMarkers(relativePath) {
  const extension = path.extname(relativePath);
  if (extension === ".yml" || extension === ".yaml") {
    return ["#"];
  }

  if (CODE_EXTENSIONS.has(extension)) {
    return ["//"];
  }

  return [];
}

function findFirstCommentMarker(strippedLine, markers) {
  return (
    markers
      .map((marker) => ({ marker, index: strippedLine.indexOf(marker) }))
      .filter(({ index }) => index >= 0)
      .sort((left, right) => left.index - right.index)[0] ?? null
  );
}

function extractDebtMarkerScanText({
  line,
  strippedLine,
  relativePath,
  commentState,
}) {
  const extension = path.extname(relativePath);
  if (extension === ".md") {
    return { text: line, commentState };
  }

  if (extension === ".json") {
    return { text: "", commentState };
  }

  const pieces = [];
  let nextCommentState = commentState;
  let cursor = 0;

  while (cursor < line.length) {
    if (nextCommentState.inBlockComment) {
      const blockEnd = strippedLine.indexOf("*/", cursor);
      if (blockEnd < 0) {
        pieces.push(line.slice(cursor));
        return { text: pieces.join(" "), commentState: nextCommentState };
      }

      pieces.push(line.slice(cursor, blockEnd));
      cursor = blockEnd + 2;
      nextCommentState = { inBlockComment: false };
      continue;
    }

    const blockStart = CODE_EXTENSIONS.has(extension)
      ? strippedLine.indexOf("/*", cursor)
      : -1;
    const lineCommentMatch = findFirstCommentMarker(
      strippedLine.slice(cursor),
      getLineCommentMarkers(relativePath),
    );
    const absoluteLineCommentStart = lineCommentMatch
      ? cursor + lineCommentMatch.index
      : -1;

    if (
      absoluteLineCommentStart >= 0 &&
      (blockStart < 0 || absoluteLineCommentStart < blockStart)
    ) {
      pieces.push(
        line.slice(absoluteLineCommentStart + lineCommentMatch.marker.length),
      );
      break;
    }

    if (blockStart < 0) {
      break;
    }

    const blockEnd = strippedLine.indexOf("*/", blockStart + 2);
    if (blockEnd < 0) {
      pieces.push(line.slice(blockStart + 2));
      nextCommentState = { inBlockComment: true };
      break;
    }

    pieces.push(line.slice(blockStart + 2, blockEnd));
    cursor = blockEnd + 2;
  }

  return {
    text: pieces.join(" "),
    commentState: nextCommentState,
  };
}

function collectWeakAssertionFindings({
  relativePath,
  lines,
  structuralLines,
}) {
  const findings = [];
  const reportedLines = new Set();

  structuralLines.forEach((line, index) => {
    if (!/\bexpect\s*\(/u.test(line)) {
      return;
    }

    const statementLines = [];
    for (
      let statementIndex = index;
      statementIndex < Math.min(index + 12, structuralLines.length);
      statementIndex += 1
    ) {
      statementLines.push(structuralLines[statementIndex]);
      if (/;\s*$/u.test(structuralLines[statementIndex])) {
        break;
      }
    }

    const statement = statementLines.join("\n");
    if (
      /\.not\s*\.\s*(?:toBeTruthy|toBeDefined)\s*\(/u.test(statement) ||
      !WEAK_ASSERTION_PATTERN.test(statement)
    ) {
      return;
    }

    const lineNumber = index + 1;
    if (reportedLines.has(lineNumber)) {
      return;
    }

    reportedLines.add(lineNumber);
    findings.push(
      createFinding({
        rule: "weak-test-assertion",
        file: relativePath,
        line: lineNumber,
        message:
          "weak assertion should be replaced with a behavior-specific expectation",
        snippet: lines[index],
      }),
    );
  });

  return findings;
}

function collectLowValueTestFindings({ relativePath, lines, structuralLines }) {
  const findings = [];

  lines.forEach((line, index) => {
    const titleMatch = line.match(INLINE_TEST_TITLE_PATTERN);
    if (!titleMatch) {
      return;
    }

    const title = titleMatch[2].replace(/\s+/gu, " ").trim();
    const structuralBlock = structuralLines.slice(index, index + 20).join("\n");
    const lineNumber = index + 1;

    if (
      /\b(?:transport )?spy is active\b/iu.test(title) &&
      /expect\([^)]+\)\.toHaveBeenCalledTimes\s*\(\s*0\s*\)/u.test(
        structuralBlock,
      )
    ) {
      findings.push(
        createFinding({
          rule: "setup-only-test",
          file: relativePath,
          line: lineNumber,
          message:
            "setup-only test should be removed or folded into a behavior test",
          snippet: line,
        }),
      );
      return;
    }

    if (
      /\breturns the provided\b/iu.test(title) &&
      /expect\s*\([\s\S]*\)\s*\.\s*toEqual\s*\(/u.test(structuralBlock)
    ) {
      findings.push(
        createFinding({
          rule: "identity-wrapper-test",
          file: relativePath,
          line: lineNumber,
          message:
            "identity wrapper test should be removed or replaced with a real contract invariant",
          snippet: line,
        }),
      );
    }
  });

  return findings;
}

function hasMutableJsxListKey(line) {
  return (
    JSX_KEY_TEMPLATE_PATTERN.test(line) &&
    JSX_KEY_MUTABLE_MEMBER_PATTERN.test(line) &&
    JSX_KEY_POSITION_PATTERN.test(line)
  );
}

function scanSourceFile({ relativePath, content, reportSourceDebt = true, today = new Date().toISOString().slice(0, 10) }) {
  if (VENDORED_RUST_SOURCE_PATTERN.test(relativePath)) {
    return [];
  }
  const lines = content.split(/\r?\n/u);
  const findings = [];
  const testPath = isTestPath(relativePath);
  if (!testPath && /^(?:api\/(?:apps|crates)|web\/(?:app|packages))\/.*\bsrc\/.*\.(?:rs|[jt]sx?)$/u.test(relativePath)) {
    for (const hit of inspectPluginBoundary(relativePath, content)) {
      findings.push(createFinding({
        ...hit,
        severity: hit.observation ? "warning" : "error",
        message: hit.observation ? "Existing branding binding; do not extend" : "Keep host logic plugin-neutral and launch workers only through WorkerSupervisor",
        snippet: lines[hit.line - 1],
      }));
    }
  }
  const structuralLines = testPath ? lines.map(stripStringLiterals) : [];
  let debtMarkerCommentState = { inBlockComment: false };

  lines.forEach((line, index) => {
    const lineNumber = index + 1;
    const strippedLine = testPath ? structuralLines[index] : stripStringLiterals(line);
    const debtScanText = extractDebtMarkerScanText({
      line,
      strippedLine,
      relativePath,
      commentState: debtMarkerCommentState,
    });
    debtMarkerCommentState = debtScanText.commentState;

    if (
      !testPath &&
      isCodeFile(relativePath) &&
      FIELD_CONTRACT_COMPAT_MARKER_TEXT.test(debtScanText.text)
    ) {
      const marker = /@field-contract-compat\s+source=(\S+)\s+alias=(\S+)\s+remove_by=(\d{4}-\d{2}-\d{2})(?=\s|$)/u.exec(debtScanText.text);
      const deadline = marker?.[3];
      const parsedDeadline = deadline ? new Date(`${deadline}T00:00:00Z`) : null;
      const validDeadline = parsedDeadline && !Number.isNaN(parsedDeadline.valueOf())
        && parsedDeadline.toISOString().slice(0, 10) === deadline;
      const invalid = !marker || !validDeadline;
      const expired = !invalid && deadline < today;
      findings.push(
        createFinding({
          severity: invalid || expired ? "error" : "warning",
          rule: invalid ? "invalid-field-contract-compat-marker"
            : expired ? "expired-field-contract-compat-marker"
              : "field-contract-compat-marker",
          file: relativePath,
          line: lineNumber,
          message: invalid
            ? "field compatibility requires source, alias and a real remove_by calendar date"
            : expired
              ? "field compatibility review deadline has passed; resolve the contract and migration evidence"
              : "front-back field compatibility alias must stay visible in QA reports until removed",
          snippet: line,
        }),
      );
    } else if (
      reportSourceDebt && DEBT_MARKER_PATTERN.test(debtScanText.text) &&
      !isBenignMarkerLine(line)
    ) {
      findings.push(
        createFinding({
          rule: "source-debt-marker",
          file: relativePath,
          line: lineNumber,
          message:
            "source declares actionable TODO/FIXME/HACK debt or an explicit @deprecated API; review its owner and removal path",
          snippet: line,
        }),
      );
    }

    if (
      !testPath &&
      path.extname(relativePath) === ".tsx" &&
      hasMutableJsxListKey(line)
    ) {
      findings.push(
        createFinding({
          severity: "error",
          rule: "mutable-jsx-list-key",
          file: relativePath,
          line: lineNumber,
          message:
            "JSX list key uses editable-looking data plus position; use a stable row id to avoid remounting focused controls",
          snippet: line,
        }),
      );
    }

    if (
      isProductionApiRustSource(relativePath) &&
      REQWEST_CLIENT_CONSTRUCTOR_PATTERN.test(strippedLine) &&
      !OUTBOUND_HTTP_CLIENT_OWNER_ALLOWLIST.has(relativePath)
    ) {
      findings.push(
        createFinding({
          severity: "error",
          rule: "unowned-outbound-http-client",
          file: relativePath,
          line: lineNumber,
          message:
            "production modules must obtain HTTP clients from the Host-owned Network Egress boundary",
          snippet: line,
        }),
      );
    }

    if (!testPath) {
      return;
    }

    const structuralLine = structuralLines[index];

    if (FOCUSED_TEST_PATTERN.test(structuralLine)) {
      findings.push(
        createFinding({
          severity: "error",
          rule: "focused-test",
          file: relativePath,
          line: lineNumber,
          message: "focused test would make CI execute an incomplete test set",
          snippet: line,
        }),
      );
    }

    if (SKIPPED_TEST_PATTERN.test(structuralLine)) {
      findings.push(
        createFinding({
          rule: "skipped-test",
          file: relativePath,
          line: lineNumber,
          message:
            "skipped or todo test needs an explicit owner and removal path",
          snippet: line,
        }),
      );
    }
  });

  if (testPath) {
    findings.push(
      ...collectLowValueTestFindings({
        relativePath,
        lines,
        structuralLines,
      }),
    );
    findings.push(
      ...collectWeakAssertionFindings({
        relativePath,
        lines,
        structuralLines,
      }),
    );
  }

  return findings;
}

function countLines(content) {
  if (content.length === 0) {
    return 0;
  }

  return content.endsWith("\n")
    ? content.split("\n").length - 1
    : content.split("\n").length;
}

function isFileSizePressureExempt(relativePath) {
  // File-size pressure measures hand-maintained code. Installed plugin copies and vendored
  // upstream crates have separate provenance evidence; ordinary first-party source stays covered.
  return (
    INSTALLED_PLUGIN_COPY_PATTERN.test(relativePath) ||
    VENDORED_RUST_SOURCE_PATTERN.test(relativePath)
  );
}

function collectLinePressureFindings({ relativePath, content }) {
  if (!isCodeFile(relativePath) || isFileSizePressureExempt(relativePath)) {
    return [];
  }

  const lines = countLines(content);
  if (lines < 1200) {
    return [];
  }

  const testPath = isTestPath(relativePath);

  return [
    createFinding({
      severity: lines > 1500 && !relativePath.startsWith("api/vendor/") ? "error" : "warning",
      rule: testPath ? "test-file-size-pressure" : "file-size-pressure",
      file: relativePath,
      message:
        lines >= 1500
          ? testPath
            ? "test file is at or over the repository split pressure line"
            : "file is at or over the repository split pressure line"
          : testPath
            ? "test file is approaching the repository split pressure line"
            : "file is approaching the repository split pressure line",
      snippet: `${lines} lines`,
    }),
  ];
}

function collectDirectoryPressureFindings(files) {
  const counts = new Map();

  for (const { relativePath } of files) {
    if (!isCodeFile(relativePath)) {
      continue;
    }

    const directory = path.posix.dirname(relativePath);
    counts.set(directory, (counts.get(directory) || 0) + 1);
  }

  return [...counts.entries()]
    .filter(([, count]) => count > 15)
    .sort((left, right) => right[1] - left[1])
    .map(([directory, count]) =>
      createFinding({
        severity: directory.startsWith("api/vendor/") ? "warning" : "error",
        rule: "directory-pressure",
        file: directory,
        message:
          "directory has more than 15 source files and should be reviewed for owner subfolders",
        snippet: `${count} files`,
      }),
    );
}

function collectDuplicateTestTitleFindings(fileContents) {
  const byTitle = new Map();

  for (const { relativePath, content } of fileContents) {
    if (!isTestPath(relativePath)) {
      continue;
    }

    let match = TEST_TITLE_PATTERN.exec(content);
    while (match) {
      const title = match[2].replace(/\s+/gu, " ").trim();
      if (title) {
        const entries = byTitle.get(title) || [];
        entries.push(relativePath);
        byTitle.set(title, entries);
      }
      match = TEST_TITLE_PATTERN.exec(content);
    }
  }

  return [...byTitle.entries()]
    .filter(([, files]) => new Set(files).size > 1)
    .map(([title, files]) =>
      createFinding({
        rule: "duplicate-test-title",
        file: [...new Set(files)].sort().join(", "),
        message: "duplicate test title makes failure triage less precise",
        snippet: title,
      }),
    );
}

function* scanFileContents(files, findings, trackedFiles) {
  // Keep only the current body and its scan temporaries, rather than all bodies.
  // The file inventory, findings and duplicate-title index retain their existing costs.
  for (const { absolutePath, relativePath } of files) {
    const fileContent = {
      relativePath,
      content: fs.readFileSync(absolutePath, "utf8"),
    };
    // Only omit advisory debt from local installation copies, never from source or unknown provenance.
    const reportSourceDebt = !INSTALLED_PLUGIN_COPY_PATTERN.test(relativePath)
      || trackedFiles === null || trackedFiles.has(relativePath);
    findings.push(...scanSourceFile({ ...fileContent, reportSourceDebt }));
    findings.push(...collectLinePressureFindings(fileContent));
    yield fileContent;
  }
}

function collectTrackedFiles(repoRoot) {
  const result = spawnSync(
    "git",
    ["-C", repoRoot, "ls-files", "-z", "--", ...ROOT_ENTRIES],
    {
      encoding: "utf8",
      maxBuffer: 8 * 1024 * 1024,
      stdio: ["ignore", "pipe", "ignore"],
    },
  );

  if (result.error || result.status !== 0) {
    return null;
  }

  return new Set(result.stdout.split("\0").filter(Boolean).map(normalizePath));
}

function shouldReportTrackedArtifact(relativePath, trackedFiles) {
  return trackedFiles === null || trackedFiles.has(relativePath);
}

function collectLocalArtifactFindings(files, { trackedFiles = null } = {}) {
  return files.flatMap(({ relativePath }) => {
    if (!shouldReportTrackedArtifact(relativePath, trackedFiles)) {
      return [];
    }

    if (LOCAL_ENV_ARTIFACT_PATTERN.test(relativePath)) {
      return [
        createFinding({
          rule: "tracked-env-artifact",
          file: relativePath,
          message:
            "local env files should be untracked or converted to an example/template file",
        }),
      ];
    }

    if (BUILD_ARTIFACT_PATTERN.test(relativePath)) {
      return [
        createFinding({
          rule: "tracked-build-artifact",
          file: relativePath,
          message: "generated build metadata should not be tracked as source",
        }),
      ];
    }

    if (ROOT_SCRATCH_ARTIFACT_PATTERN.test(relativePath)) {
      return [
        createFinding({
          rule: "root-scratch-artifact",
          file: relativePath,
          message: "root-level scratch files should not be tracked as source",
        }),
      ];
    }

    return [];
  });
}

function collectRepoHygieneFindings({
  repoRoot = getRepoRoot(),
  trackedFiles = collectTrackedFiles(repoRoot),
} = {}) {
  const files = collectSourceFiles(repoRoot);
  const findings = [];

  findings.push(...collectLocalArtifactFindings(files, { trackedFiles }));

  // Exhaust the single-pass scan through the existing iterable title collector.
  const duplicateTitleFindings = collectDuplicateTestTitleFindings(
    scanFileContents(files, findings, trackedFiles),
  );

  findings.push(...collectDirectoryPressureFindings(files));
  findings.push(...duplicateTitleFindings);

  return findings;
}

function summarizeFindings(findings) {
  const summary = {
    total: findings.length,
    errors: findings.filter((finding) => finding.severity === "error").length,
    warnings: findings.filter((finding) => finding.severity === "warning")
      .length,
    byRule: {},
  };

  for (const finding of findings) {
    summary.byRule[finding.rule] = (summary.byRule[finding.rule] || 0) + 1;
  }

  return summary;
}

function parseRepoHygieneCliArgs(argv = []) {
  const options = {
    help: false,
    maxFindings: DEFAULT_MAX_FINDINGS,
  };

  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];

    if (arg === "-h" || arg === "--help") {
      return { ...options, help: true };
    }

    if (arg === "--max-findings") {
      const value = argv[index + 1];
      if (!value || value.startsWith("--")) {
        throw new Error("--max-findings requires a value");
      }
      options.maxFindings = Number.parseInt(value, 10);
      index += 1;
      continue;
    }

    if (arg.startsWith("--max-findings=")) {
      options.maxFindings = Number.parseInt(
        arg.slice("--max-findings=".length),
        10,
      );
      continue;
    }

    throw new Error(`Unknown repo-hygiene option: ${arg}`);
  }

  if (!Number.isFinite(options.maxFindings) || options.maxFindings <= 0) {
    throw new Error("--max-findings must be a positive integer");
  }

  return options;
}

function writeReport({ repoRoot, findings, suppressed = [], maxFindings }) {
  const outputDir = path.join(repoRoot, OUTPUT_ROOT);
  fs.mkdirSync(outputDir, { recursive: true });

  const report = {
    status: findings.some((finding) => finding.severity === "error")
      ? "failed"
      : "passed",
    summary: {
      ...summarizeFindings(findings),
      suppressedWarnings: suppressed.length,
    },
    findings: findings.slice(0, maxFindings),
    suppressed: suppressed.slice(0, maxFindings),
    truncated: findings.length > maxFindings,
  };

  const reportPath = path.join(outputDir, REPORT_FILE);
  fs.writeFileSync(reportPath, `${JSON.stringify(report, null, 2)}\n`, "utf8");

  return { report, reportPath };
}

function usage(writeStdout = (text) => process.stdout.write(text)) {
  writeStdout(
    "Usage: node scripts/node/tooling.js repo-hygiene [--max-findings <n>]\n" +
      "Scans repository hygiene signals: debt markers, field contract compatibility markers, weak assertions, duplicate tests, file and directory pressure.\n",
  );
}

async function main(argv = [], deps = {}) {
  const options = parseRepoHygieneCliArgs(argv);
  const writeStdout =
    deps.writeStdout || ((text) => process.stdout.write(text));
  const writeStderr =
    deps.writeStderr || ((text) => process.stderr.write(text));

  if (options.help) {
    usage(writeStdout);
    return 0;
  }

  const repoRoot = deps.repoRoot || getRepoRoot();
  const findings = (deps.collectFindingsImpl || collectRepoHygieneFindings)({
    repoRoot,
  });
  const trackedWarnings = loadTrackedWarnings(repoRoot);
  const partitioned = partitionTrackedWarnings(findings, trackedWarnings);
  const { report, reportPath } = writeReport({
    repoRoot,
    findings: partitioned.active,
    suppressed: partitioned.suppressed,
    maxFindings: options.maxFindings,
  });

  writeStdout(
    `[1flowbase-repo-hygiene] ${report.summary.total} findings ` +
      `(${report.summary.errors} errors, ${report.summary.warnings} warnings). ` +
      `Report: ${normalizePath(path.relative(repoRoot, reportPath))}\n`,
  );

  for (const finding of partitioned.active.filter(
    (candidate) => candidate.severity === "error",
  )) {
    writeStderr(
      `[repo-hygiene:${finding.rule}] ${finding.file}` +
        `${finding.line ? `:${finding.line}` : ""} ${finding.message}\n`,
    );
  }

  return report.summary.errors > 0 ? 1 : 0;
}

module.exports = {
  OUTBOUND_HTTP_CLIENT_OWNER_ALLOWLIST,
  collectDirectoryPressureFindings,
  collectDuplicateTestTitleFindings,
  collectRepoHygieneFindings,
  collectSourceFiles,
  collectTrackedFiles,
  loadTrackedWarnings,
  main,
  parseRepoHygieneCliArgs,
  partitionTrackedWarnings,
  scanSourceFile,
  summarizeFindings,
  writeReport,
};
