const fs = require('node:fs');
const path = require('node:path');
const { maskRustText, maskTestOnlyItems, delimitedEnd } = require('../check-rust-backend/source.js');

const DATA_TABLE = 'web/app/src/shared/ui/data-table/DataTable.tsx';
const COUNT_FREE_BAR = 'web/app/src/shared/ui/data-table/CountFreePaginationBar.tsx';
const TABLE_GRID = 'web/app/src/features/frontstage/components/data-blocks/table/view/TableGrid.tsx';
const GUARDED = new Set(['runtime_record_repository.rs', 'application_scope.rs', 'management_queries.rs', 'external_mapping.rs']);
const REPORT = 'tmp/test-governance/pagination-hygiene.json';
const WINDOW = /\bcount\s*\(\s*\*\s*\)\s*over\s*\(\s*\)/i;

function* rustFiles(root, dir = 'api/crates') {
  for (const entry of fs.readdirSync(path.join(root, dir), { withFileTypes: true })) {
    const file = `${dir}/${entry.name}`;
    if (entry.isDirectory() && !['target', '_tests', 'tests', 'test', '__tests__'].includes(entry.name)) {
      yield* rustFiles(root, file);
    } else if (entry.isFile() && file.endsWith('.rs') && !/(?:^|[_/])tests?\.rs$/.test(file)) {
      yield file;
    }
  }
}

// Recognize an explicit recount inside the empty-page branch, not an unrelated
// count query elsewhere in the file. Both inputs retain original source offsets.
function hasEmptyRecount(code, source, sqlIndex) {
  const nextFunction = /\bfn\s+\w+/g;
  nextFunction.lastIndex = sqlIndex;
  const end = nextFunction.exec(code)?.index ?? code.length;
  const tail = code.slice(sqlIndex, end);
  for (const guard of tail.matchAll(/\bif\s+[^;{}]*?\.\s*is_empty\s*\(\s*\)[^;{}]*\{/g)) {
    const start = sqlIndex + guard.index + guard[0].length - 1;
    const close = delimitedEnd(code, start);
    if (!close) continue;
    const body = code.slice(start, close);
    if (/\b(?:\w+_count(?:_\w+)?|count_\w+)\s*\(/.test(body)) return true;
    for (const literal of body.matchAll(/"[^"]*"/g)) {
      const at = start + literal.index;
      if (/\bselect\s+count\s*\(/i.test(source.slice(at, at + literal[0].length))) return true;
    }
  }
  return false;
}

function scanRust(file, source, add) {
  if (!/total_count|\bpage\b|\bcount\s*\(/i.test(source)) return;
  const code = maskTestOnlyItems(maskRustText(source));
  for (const m of code.matchAll(/\btotal_count\s*\.\s*unwrap_or(?:_else)?\s*\(/g)) {
    const end = delimitedEnd(code, m.index + m[0].length - 1);
    if (end && /\.\s*len\s*\(\s*\)/.test(code.slice(m.index, end))) {
      add(m.index, 'error', 'forged-page-total', 'Do not use the current page length as a missing total.');
    }
  }
  if (file !== 'api/crates/domain/src/pagination.rs') {
    for (const m of code.matchAll(/\(\s*page\s*(?:\.\s*max\s*\(\s*1\s*\)\s*)?-\s*1\s*\)\s*\*\s*page_size\b/g)) {
      add(m.index, GUARDED.has(path.basename(file)) ? 'error' : 'warning', 'unchecked-pagination-offset',
        'Use the checked offset helper on domain::PageRequest.');
    }
  }
  if (!file.startsWith('api/crates/storage/') || !WINDOW.test(source)) return;
  for (const literal of code.matchAll(/"[^"]*"/g)) {
    const sql = source.slice(literal.index, literal.index + literal[0].length);
    const statement = sql.replace(/--[^\n]*|\/\*[\s\S]*?\*\/|'(?:''|[^'])*'/g,
      text => text.replace(/[^\n]/g, ' '));
    const window = WINDOW.exec(statement);
    if (window && /\boffset\b/i.test(statement) && !hasEmptyRecount(code, source, literal.index)) {
      add(literal.index + window.index, 'error', 'window-count-over-empty-page',
        'An empty OFFSET page has no window count; fetch the total independently.');
    }
  }
}

// Walk top-level JSX attributes, skipping nested expressions (including arrows
// and object literals) rather than searching the rest of the component.
function tablePagination(code, start) {
  const attr = /\s+pagination\s*=\s*\{/y;
  for (let i = start; i < code.length && code[i] !== '>'; i++) {
    attr.lastIndex = i;
    const match = attr.exec(code);
    if (match) {
      const open = attr.lastIndex - 1;
      const end = delimitedEnd(code, open);
      if (end) return { at: i + match[0].indexOf('pagination'), expr: code.slice(open + 1, end - 1).trim() };
      break;
    }
    if (code[i] === '{') {
      const end = delimitedEnd(code, i);
      if (!end) break;
      i = end - 1;
    }
  }
  return null;
}

function gatesNumberedPagination(expr) {
  // Replace the complete numbered options object with a token so a nested
  // conditional or an unrelated false elsewhere cannot satisfy the guard.
  const open = expr.indexOf('{');
  const end = delimitedEnd(expr, open);
  if (end) expr = expr.slice(0, open) + 'options' + expr.slice(end);
  return expr === 'false' ||
    /^(?:isCountFree|(?:records\.data\??\.)?total\s*===?\s*null)\s*\?\s*false\s*:\s*\w+$/.test(expr) ||
    /^typeof\s+(?:(?:records\.data\??\.)?total|numericTotal)\s*===\s*['"]number['"]\s*\?\s*\w+\s*:\s*false$/.test(expr);
}

function scanFrontend(file, source, add) {
  const report = (at, message) => add(at, 'error', 'datatable-cursor-required-total', message);
  const code = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`/g,
    text => /^(['"])number\1$/.test(text) ? text : text.replace(/[^\n]/g, ' '));
  if (file !== TABLE_GRID) {
    const name = file === DATA_TABLE ? 'DataTableCursorPagination' : 'CountFreePaginationBarProps';
    const type = new RegExp(`\\b(?:type|interface)\\s+${name}\\b([^;{}]*)`).exec(code);
    const start = type ? type.index + type[0].length : 0;
    const body = code[start] === '{' ? code.slice(start, delimitedEnd(code, start)) : '';
    const field = /(?:^|[;,{\n])\s*(?:readonly\s+)?(total)\s*:/.exec(body);
    if (field) report(start + field.index + field[0].indexOf('total'), 'Cursor pagination must not require total.');
    else if (file === DATA_TABLE && !/\bCountFreePaginationBarProps\b/.test(type?.[1] ?? '') &&
      !/(?:^|[;,{\n])\s*(?:readonly\s+)?total\s*\?\s*:/.test(body)) {
      report(type?.index ?? 0, 'Cursor pagination must inherit CountFreePaginationBarProps or declare an optional total.');
    }
    return;
  }
  for (const bar of code.matchAll(/<NumberedPaginationBar\b/g)) {
    if (!/records\.data\?\.total\s*!=\s*null\s*&&\s*\(\s*$/.test(code.slice(0, bar.index))) {
      report(bar.index, 'Only render the numbered footer for a known total.');
    }
  }
  const fallback = /\btotal\s*(?::|=\s*\{)\s*records\.data\?\.total\s*\?\?\s*0\b/.exec(code);
  if (fallback) report(fallback.index, 'Use the narrowed total instead of defaulting it to zero.');
  const tables = [...code.matchAll(/<Table\b(?:<[^<>]+>)?(?=\s|\/?>)/g)];
  if (!tables.length) report(Math.max(0, code.search(/\btotal\b/)), 'Expected a Table with guarded pagination.');
  for (const table of tables) {
    const prop = tablePagination(code, table.index + table[0].length);
    if (!prop || !gatesNumberedPagination(prop.expr)) {
      report(prop?.at ?? table.index, 'Disable numbered Table pagination when total is unknown.');
    }
  }
}

function main(argv = [], deps = {}) {
  const write = deps.writeStdout || (text => process.stdout.write(text));
  if (argv.length === 1 && ['-h', '--help'].includes(argv[0])) {
    write('Usage: node scripts/node/tooling.js pagination-hygiene\n');
    return 0;
  }
  if (argv.length) throw new Error(`Unknown pagination-hygiene option: ${argv[0]}`);
  const root = deps.repoRoot || path.resolve(__dirname, '../../..');
  const findings = [];
  for (const file of [...rustFiles(root)].sort().concat(DATA_TABLE, COUNT_FREE_BAR, TABLE_GRID)) {
    const source = fs.readFileSync(path.join(root, file), 'utf8');
    const scan = file.endsWith('.rs') ? scanRust : scanFrontend;
    scan(file, source, (at, severity, rule, message) => {
      const line = source.slice(0, at).split('\n').length;
      findings.push({ severity, rule, file, line, message, snippet: source.split('\n')[line - 1].trim().slice(0, 240) });
    });
  }
  const errors = findings.filter(f => f.severity === 'error').length;
  const summary = { total: findings.length, errors, warnings: findings.length - errors };
  const output = path.join(root, REPORT);
  fs.mkdirSync(path.dirname(output), { recursive: true });
  fs.writeFileSync(output, JSON.stringify({ summary, findings }, null, 2) + '\n');
  write(`[1flowbase-pagination-hygiene] ${errors} errors, ${summary.warnings} warnings. Report: ${REPORT}\n`);
  return errors ? 1 : 0;
}

module.exports = { main };
