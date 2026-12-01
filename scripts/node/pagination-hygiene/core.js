const fs = require('node:fs');
const path = require('node:path');
const { maskRustText, maskTestOnlyItems, delimitedEnd } = require('../check-rust-backend/source.js');

const DATA_TABLE = 'web/app/src/shared/ui/data-table/DataTable.tsx';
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

function scanFrontend(file, source, add) {
  // Keep offsets intact while ignoring comments and quoted type names/labels.
  const code = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g,
    text => text.replace(/[^\n]/g, ' '));
  if (file === DATA_TABLE) {
    const type = /\b(?:type|interface)\s+DataTableCursorPagination\b[^;{}]*\{/.exec(code);
    if (!type) return;
    const start = type.index + type[0].length - 1;
    const field = /(?:^|[;,{\n])\s*(?:readonly\s+)?(total\s*:\s*number)\b/.exec(code.slice(start, delimitedEnd(code, start)));
    if (field) add(start + field.index + field[0].indexOf(field[1]), 'error', 'datatable-cursor-required-total',
      'Cursor pagination must allow an absent or null total.');
  } else if (!/\btotal\s*===?\s*null\b/.test(code)) {
    add(Math.max(0, code.search(/\btotal\b/)), 'error', 'datatable-cursor-required-total',
      'Render count-free pagination when total is null instead of defaulting it to zero.');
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
  for (const file of [...rustFiles(root)].sort().concat(DATA_TABLE, TABLE_GRID)) {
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
