'use strict';

const { maskRustText, maskTestOnlyItems } = require('../check-rust-backend/source.js');

const runtime = 'api/crates/runtime-extension-host/src/';
const supervisor = `${runtime}worker_supervisor.rs`;
const identity = /\b(?:plugin_id|pluginId|plugin_code|pluginCode|publisher_namespace|publisherNamespace|publisher)\b/u;
const literal = /["'`][\w@./-]+["'`]/u;
const comparison = new RegExp(`${identity.source}(?:\\s*\\.\\s*as_(?:str|deref)\\(\\))?\\s*(?:[!=]==?|\\.eq\\()\\s*&?${literal.source}|${literal.source}\\s*[!=]==?\\s*(?:\\w+\\.)*${identity.source}`, 'gu');
const privateCollection = /\b(?:collection|collection_name|collectionName|owned_collection)\s*(?:[:=(]|==|!=)\s*["'`][\w@./-]+["'`]/gu;
const privatePath = /["'`][^"'`\n]*?\bplugins\/(?!capability-plugins\/1flowbase(?:\/i18n\/[\w-]+\.json)?["'`])(?:[\w-]+\.[\w.-]+\/|(?:host-extensions|installed|providers|capability-plugins|data-sources)\/[\w.-]+(?:\/|["'`]))/gu;
const installedJoin = /\.join\(\s*"installed"\s*\)\s*\.join\(\s*"[\w.-]+"\s*\)/gu;

// Blueprint: observe only this existing branding binding. A changed or second binding blocks.
const brandingFile = 'api/apps/api-server/src/extension_bus/interface_contributions/system.rs';
const brandingBinding = `service.publisher_namespace == "taichuy"
                            && service.plugin_code == "commercial-license"
                    })
                    .map(|service| {
                        let family_dir = std::path::Path::new(&state.provider_install_root)
                            .join("installed")
                            .join("commercial-license");`;
const blank = text => text.replace(/[^\n]/gu, ' ');

// Retain literal values for policy checks without interpreting diagnostic strings as code.
function productionText(source, rust) {
  if (!rust) return source.replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\/\/[^\n]*|\/\*[\s\S]*?\*\//gu,
    token => token.startsWith('/') ? blank(token) : token);
  const code = maskTestOnlyItems(maskRustText(source));
  return code.replace(/"\s*"/gu, (token, offset) => {
    const value = source.slice(offset, offset + token.length);
    return /^"[\w@./-]*"$/u.test(value) ? value : token;
  });
}

function checkWorker(file, code, report, sourceText) {
  for (const match of code.matchAll(/\bCommand\s*::\s*new\s*\(/gu)) {
    if (file !== supervisor) {
      report('plugin-worker-spawn', match.index);
      continue;
    }
    // Require clearing the actual command immediately, not merely somewhere in the file.
    const binding = code.slice(0, match.index).match(/\blet\s+mut\s+(\w+)\s*=\s*(?:\w+\s*::\s*)*$/u);
    const tail = code.slice(match.index);
    if (!binding || !new RegExp(`^[^;]+;\\s*${binding[1]}\\s*\\.\\s*env_clear\\s*\\(\\s*\\)`).test(tail)) {
      report('plugin-worker-env', match.index);
    }
  }
  // Only the audited ambient allowlist and supervisor-owned values can enter a worker.
  if (file === supervisor) {
    // The injected lookup is itself an ambient read. Check the complete proxy
    // loop so neither side of a mapping can be widened to arbitrary secrets.
    code = code
      .replace(/configure_environment\(&mut command, &temp, \|key\| env::var_os\(key\)\)/gu, blank)
      .replace(/for\s+key\s+in\s*\[\s*(?:"(?:LANG|LC_ALL|TZ|SSL_CERT_FILE|SSL_CERT_DIR)"\s*,?\s*)+\]\s*\{\s*if\s+let\s+Some\(value\)\s*=\s*(?:env::var_os|lookup)\(key\)\s*\{\s*\w+\.env\(key,\s*value\);\s*\}\s*\}/gu, blank)
      .replace(/for key in \["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"\] \{\s*let replacement = lookup\(&format!\("\s*"\)\);\s*for spelling in \[key\.to_owned\(\), key\.to_ascii_lowercase\(\)\] \{\s*let value = if mode == "inherit" \{\s*lookup\(&spelling\)\s*\} else \{\s*replacement\.clone\(\)\s*\};\s*if let Some\(value\) = value\.filter\(\|v\| !v\.is_empty\(\)\) \{\s*command\.env\(spelling, value\);\s*\}\s*\}\s*\}/gu,
        (loop, offset) => sourceText.slice(offset, offset + loop.length).includes('format!("API_WORKER_{key}")') ? blank(loop) : loop)
      .replace(/lookup\("API_WORKER_(?:PROXY_POLICY|TOOL_DIRS)"\)|env::var_os\("SystemRoot"\)/gu, blank)
      .replace(/\.env\(\s*(?:"(?:TMPDIR|TMP|TEMP)",\s*&temp\.0|"1FLOWBASE_WORKER_PROTOCOL",\s*spec\.protocol|"(?:USERPROFILE|HOME)", &home|"SystemRoot", &root|"PATH", env::join_paths\(dirs\)\.map_err\(io::Error::other\)\?)\s*\)/gu, blank);
    for (const hit of code.matchAll(/\blookup\s*\(/gu)) report('plugin-worker-env', hit.index);
  }
  for (const hit of code.matchAll(/\b(?:env\s*::\s*vars?(?:_os)?|envs?)\s*\(/gu)) report('plugin-worker-env', hit.index);
}

function inspect(file, source) {
  if (/(?:^|\/)(?:_tests|__tests__|tests?|fixtures|test-fixtures)\/|(?:^|[._/])(?:tests?|spec)\.[^.]+$/u.test(file)) return [];
  const worker = file.startsWith(runtime);
  if (!worker && !identity.test(source) && !/collection|plugins\/|installed|request_logs/u.test(source)) return [];
  const code = productionText(source, file.endsWith('.rs'));
  const hits = [];
  const observed = file === brandingFile ? code.indexOf(brandingBinding) : -1;
  function report(rule, index) {
    const line = source.slice(0, index).split('\n').length;
    const observation = observed >= 0 && index >= observed && index < observed + brandingBinding.length;
    if (!hits.some(hit => hit.rule === rule && hit.line === line && hit.observation === observation)) {
      hits.push({ rule, file, line, observation });
    }
  }
  if (identity.test(code)) {
    for (const hit of code.matchAll(comparison)) report('plugin-identity-branch', hit.index);
    for (const hit of code.matchAll(/\bmatches!\s*\(([^;]+?),\s*([^)]+)/gu)) {
      if (identity.test(hit[1]) && literal.test(hit[2])) report('plugin-identity-branch', hit.index);
    }
    for (const hit of code.matchAll(/\b(?:match|switch)\s*([^{;]+)\{([^{}]*)/gu)) {
      if (identity.test(hit[1]) && literal.test(hit[2])) report('plugin-identity-branch', hit.index);
    }
  }
  for (const pattern of [privateCollection, privatePath, installedJoin, /["'`]request_logs["'`]/gu]) {
    for (const hit of code.matchAll(pattern)) report('plugin-private-data', hit.index);
  }
  if (worker) checkWorker(file, code, report, source);
  return hits;
}

module.exports = { inspect };
