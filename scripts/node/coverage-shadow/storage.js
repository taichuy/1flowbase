const STORAGE = 'storage-durable-postgres';
const HOST = 'control-plane-postgres-tests';
// Shared with the monolithic verifier; changing this inventory is a coverage contract change.
const INTEGRATIONS = ['mcp_instance_copy', 'mcp_management_integration', 'file_management_backup_integration',
  'i18n_catalog_integration', 'role_policy_integration', 'plugin_network_integration', 'runtime_record_integration',
  'network_egress_integration', 'orchestration_runtime_integration', 'role_console_policy_integration'];
function storageSelection(metadata) {
  const owner = metadata.packages.find((p) => p.name === STORAGE);
  if (!owner) throw Error('missing storage coverage owner');
  const args = [], suites = [];
  for (const target of owner.targets.filter((t) => t.test)) {
    const [kind] = target.kind;
    if (!['lib', 'test', 'bin', 'example', 'bench'].includes(kind) || target['required-features']?.length) {
      throw Error(`unreviewed storage coverage target: ${target.name}`);
    }
    args.push(`--${kind}`, ...(kind === 'lib' ? [] : [target.name]));
    suites.push(kind === 'lib' ? STORAGE : `${STORAGE}::${kind === 'test' ? '' : `${kind}/`}${target.name}`);
  }
  if (!suites.includes(STORAGE)) throw Error('missing storage library');
  for (const name of INTEGRATIONS) { args.push('--test', name); suites.push(`${HOST}::${name}`); }
  return { suites, args: [...args, '-E', suites.map((id) => `binary_id(=${id})`).join(' | ')] };
}
function validateStorageInventory(inventory, suites) {
  const actual = Object.keys(inventory['rust-suites']);
  if (JSON.stringify(actual.sort()) !== JSON.stringify([...suites].sort()) ||
    actual.some((id) => !Object.values(inventory['rust-suites'][id].testcases).some((tc) => !tc.ignored && tc['filter-match']?.status !== 'mismatch'))) {
    throw Error('storage archive inventory does not match the monolithic test targets');
  }
}
module.exports = { STORAGE, HOST, INTEGRATIONS, storageSelection, validateStorageInventory };
