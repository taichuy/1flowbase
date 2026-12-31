'use strict';

function check(condition, field) {
  if (!condition) throw new Error(`Invalid compact manifest: ${field}`);
}
const text = value => typeof value === 'string' && value.trim() && value === value.trim();

// A reference only indexes the next layer. Charge each materialized occurrence
// against the same input-relative expansion budget as the Rust loader.
function schemaResolver(layers, keys, bytes) {
  let remaining = bytes * (Math.floor(Math.log2(bytes)) + 1);
  function resolve(value, level = 0, depth = 0) {
    check(depth < 128, 'schema nesting');
    remaining -= 1 + (typeof value === 'string' ? Buffer.byteLength(value) : 0);
    check(remaining >= 0, 'schema expansion');
    if (!value || typeof value !== 'object') return value;
    const child = item => resolve(item, level, depth + 1);
    if (Array.isArray(value)) return value.map(child);
    const names = Object.keys(value);
    remaining -= names.reduce((total, key) => total + Buffer.byteLength(key), 0);
    check(remaining >= 0, 'schema expansion');
    if (Object.hasOwn(value, '$s')) {
      const index = value.$s;
      check(names.length === 1 && Number.isSafeInteger(index) && index >= 0 && index < layers[level]?.length, '$s');
      return resolve(layers[level][index], level + 1, depth + 1);
    }
    if (Object.hasOwn(value, '$k')) {
      check(names.length === 1 && Array.isArray(value.$k), '$k');
      const [index, ...items] = value.$k;
      check(Number.isSafeInteger(index) && keys[index]?.length === items.length, '$k');
      remaining -= keys[index].reduce((total, name) => total + Buffer.byteLength(name), 0);
      check(remaining >= 0, 'schema expansion');
      return Object.fromEntries(keys[index].map((key, i) => [key, child(items[i])]));
    }
    return Object.fromEntries(names.map(key => [key, child(value[key])]));
  }
  return resolve;
}

function lower(manifest, bytes) {
  const { managed, permission_profiles: profiles, schema_fragments: layers = [],
    runtime, execution_mode, plugin_id, managed_service } = manifest;
  check(manifest.manifest_version === 2 && text(plugin_id) && text(execution_mode)
    && text(runtime?.entry) && text(runtime.protocol) && text(managed?.module?.module_id), 'v2 runtime');
  check(profiles && typeof profiles === 'object' && !Array.isArray(profiles), 'permission_profiles');
  for (const [name, grants] of Object.entries(profiles)) {
    check(text(name) && Array.isArray(grants) && grants.every(text) && grants.includes('service.execute')
      && new Set(grants).size === grants.length, 'permission_profiles');
  }
  const keys = Object.hasOwn(manifest, 'schema_keys') ? manifest.schema_keys : [];
  check(Array.isArray(keys) && keys.every(row => Array.isArray(row) && row.every(text)
    && new Set(row).size === row.length), 'schema_keys');
  check(Array.isArray(layers) && layers.every(Array.isArray), 'schema_fragments');
  const resolve = schemaResolver(layers, keys, bytes);
  const contributions = managed.module.contributions;
  const bindings = managed.execution_bindings;
  check(Array.isArray(contributions) && Array.isArray(bindings), 'managed');
  const generated = { contributions: [], bindings: [] };
  const ids = new Set([...contributions, ...bindings].map(item => item.contribution_id));
  check(Array.isArray(managed_service?.operations) && managed_service.operations.length, 'operations');
  for (const op of managed_service.operations) {
    const { interface_id: id, handler, permission_profile: profile, path } = op;
    check(text(id) && !ids.has(id) && !Object.hasOwn(op, 'contribution_id'), 'contribution_id');
    ids.add(id);
    check(text(handler) && text(profile) && Object.hasOwn(profiles, profile), 'handler/permission_profile');
    check(text(path) && path.startsWith('/') && !path.startsWith('//')
      && !path.startsWith('/api/console/managed-services/'), 'path');
    generated.contributions.push({ contribution_id: id, contributor_module_id: managed.module.module_id,
      point_id: '1flowbase.managed-service.operation', contract_version: '1',
      required_permissions: profiles[profile], mode: 'append' });
    generated.bindings.push({ contribution_id: id, execution_mode, runtime, handler });
    delete op.handler;
    delete op.permission_profile;
    op.contribution_id = id;
    op.path = `/api/console/managed-services/${plugin_id}${path}`;
    for (const key of ['input_schema', 'output_schema']) {
      check(Object.hasOwn(op, key), key);
      op[key] = resolve(op[key]);
    }
  }
  managed.module.contributions = generated.contributions.concat(contributions);
  managed.execution_bindings = generated.bindings.concat(bindings);
  delete manifest.permission_profiles;
  delete manifest.schema_fragments;
  delete manifest.schema_keys;
  return manifest;
}

// JSON flow collections are valid YAML across indented continuation lines.
// Wrap at record boundaries instead of recreating a single giant managed line.
function renderManaged(managed) {
  const { module, execution_bindings, ...other } = managed;
  const { contributions, ...metadata } = module;
  const records = rows => `[${rows.map(row => JSON.stringify(row)).join(',\n  ')}]`;
  const fields = obj => Object.entries(obj).map(([k, v]) => `${JSON.stringify(k)}:${JSON.stringify(v)}`);
  const moduleFields = [...fields(metadata), `"contributions":${records(contributions)}`];
  return `{${[...fields(other), `"module":{${moduleFields.join(',')}}`, `"execution_bindings":${records(execution_bindings)}`].join(',')}}`;
}

// The CLI's YAML subset uses JSON-valued managed fields and one JSON row per
// operation. Leave unrelated declarations (including declarative bindings) intact.
function expandCompactManifest(raw) {
  if (raw.trimStart().startsWith('{')) {
    const doc = JSON.parse(raw);
    return Object.hasOwn(doc, 'permission_profiles') ? JSON.stringify(lower(doc, Buffer.byteLength(raw))) : raw;
  }
  if (!/^permission_profiles:/m.test(raw)) return raw;
  const lines = raw.split(/\r?\n/);
  const doc = { runtime: {}, managed_service: { operations: [] } };
  let section, inOperations = false;
  const rows = [];
  const removed = new Set();
  const fields = new Map();
  for (const [index, line] of lines.entries()) {
    if (/^\s*(?:#|$)/.test(line)) continue;
    const top = line.match(/^(\w+):\s*(.*)$/);
    if (top) {
      section = top[1];
      inOperations = false;
      check(!fields.has(section), section);
      fields.set(section, index);
      if (['permission_profiles', 'schema_fragments', 'schema_keys', 'managed', 'manifest_version'].includes(section)) {
        doc[section] = JSON.parse(top[2]);
        if (['permission_profiles', 'schema_fragments', 'schema_keys'].includes(section)) removed.add(index);
      } else if (['plugin_id', 'execution_mode'].includes(section)) doc[section] = top[2];
    } else if (section === 'runtime') {
      const field = line.match(/^  (protocol|entry|capabilities|limits):\s*(.+)$/);
      check(field, 'runtime');
      doc.runtime[field[1]] = /^[\[{\"]/.test(field[2]) ? JSON.parse(field[2]) : field[2];
    } else if (section === 'managed_service') {
      if (/^  \S/.test(line)) inOperations = /^  operations:\s*$/.test(line);
      else if (inOperations) {
        check(line.startsWith('    - '), 'operations');
        rows.push(index);
        doc.managed_service.operations.push(JSON.parse(line.slice(6)));
      }
    }
  }
  lower(doc, Buffer.byteLength(raw));
  lines[fields.get('managed')] = `managed: ${renderManaged(doc.managed)}`;
  rows.forEach((index, i) => { lines[index] = `    - ${JSON.stringify(doc.managed_service.operations[i])}`; });
  return lines.filter((_, index) => !removed.has(index)).join('\n');
}

module.exports = { expandCompactManifest };
