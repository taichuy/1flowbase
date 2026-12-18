const path = require('node:path');
const { apiSourceOwners } = require('../testing/contracts/api-source-owners.js');
const API_PACKAGES = apiSourceOwners(path.resolve(__dirname, '../../..')).map((owner) => owner.packageName);

const BACKEND_SHARDS = [
  {
    key: 'core-libs',
    packages: [
      'domain', 'access-control', 'observability', 'runtime-profile', 'plugin-framework',
      'extension-contracts', 'extension-package-runtime', 'interface-runtime',
      'control-plane-contracts', 'control-plane-test-support', 'postgres-test-support',
      'api-test-selection',
    ],
  },
  {
    key: 'runtime-storage',
    packages: [
      'runtime-core',
      'runtime-extension-host',
      'runtime-extension-sdk',
      'sync-js-runtime',
      'orchestration-runtime',
      'storage-durable',
      'storage-ephemeral',
      'storage-object',
      'storage-durable-postgres',
    ],
  },
  {
    key: 'apps',
    packages: ['control-plane', ...API_PACKAGES, 'control-plane-postgres-tests'],
  },
];
const BACKEND_APP_TEST_SHARDS = [
  {
    key: 'control-plane',
    packages: ['control-plane'],
  },
  ...Array.from({ length: 4 }, (_, index) => ({
    key: `api-server-${index + 1}-of-4`,
    packages: [...API_PACKAGES],
    nextestPartition: `hash:${index + 1}/4`,
  })),
];
const BACKEND_RUNTIME_STORAGE_TEST_SHARDS = [
  {
    key: 'runtime-storage-fast',
    coverageOwnedPackages: ['runtime-extension-host', 'orchestration-runtime'],
    packages: [
      'runtime-core',
      'runtime-extension-host',
      'runtime-extension-sdk',
      'sync-js-runtime',
      'orchestration-runtime',
      'storage-durable',
      'storage-ephemeral',
      'storage-object',
    ],
  },
  ...Array.from({ length: 4 }, (_, index) => ({
    key: `storage-postgres-${index + 1}-of-4`,
    coverageOwnedPackages: ['storage-durable-postgres'],
    packages: ['storage-durable-postgres', 'control-plane-postgres-tests'],
    nextestPartition: `hash:${index + 1}/4`,
  })),
];
const BACKEND_TEST_SHARDS = [
  ...BACKEND_SHARDS,
  ...BACKEND_RUNTIME_STORAGE_TEST_SHARDS,
  ...BACKEND_APP_TEST_SHARDS,
];
const BACKEND_CI_TEST_SHARDS = [
  BACKEND_SHARDS.find((shard) => shard.key === 'core-libs'),
  ...BACKEND_RUNTIME_STORAGE_TEST_SHARDS,
  ...BACKEND_APP_TEST_SHARDS,
];
const BACKEND_CONSISTENCY_TARGETS = [
  {
    group: 'control-runtime',
    label: 'consistency-control-plane-state-transitions',
    packageName: 'control-plane',
    filter: 'state_transition_tests',
  },
  {
    group: 'control-runtime',
    label: 'consistency-control-plane-workspace-session',
    packageName: 'control-plane',
    filter: 'workspace_session',
  },
  {
    group: 'control-runtime',
    label: 'consistency-control-plane-model-definition-service',
    packageName: 'control-plane',
    filter: 'model_definition_service_tests',
  },
  {
    group: 'control-runtime',
    label: 'consistency-control-plane-model-definition-runtime-sync',
    packageName: 'control-plane',
    filter: 'model_definition_runtime_sync_tests',
  },
  {
    group: 'control-runtime',
    label: 'consistency-control-plane-resource-action-kernel',
    packageName: 'control-plane',
    filter: 'resource_action_tests',
  },
  {
    group: 'control-runtime',
    label: 'consistency-runtime-acl',
    packageName: 'runtime-core',
    filter: 'runtime_acl_tests',
  },
  {
    group: 'control-runtime',
    label: 'consistency-runtime-engine',
    packageName: 'runtime-core',
    filter: 'runtime_engine_tests',
  },
  {
    group: 'storage',
    label: 'consistency-storage-migration-smoke',
    packageName: 'storage-durable-postgres',
    filter: 'migration_smoke',
  },
  {
    group: 'storage',
    label: 'consistency-storage-model-definition-repository',
    packageName: 'storage-durable-postgres',
    filter: 'model_definition_repository_tests',
  },
  {
    group: 'storage',
    label: 'consistency-storage-runtime-record-repository',
    packageName: 'control-plane-postgres-tests',
    testTarget: 'runtime_record_integration',
    filter: '',
  },
  {
    group: 'storage',
    label: 'consistency-storage-orchestration-runtime-repository',
    packageName: 'control-plane-postgres-tests',
    testTarget: 'orchestration_runtime_integration',
    filter: '',
  },
  {
    group: 'storage',
    label: 'consistency-storage-physical-schema-repository',
    packageName: 'storage-durable-postgres',
    filter: 'physical_schema_repository_tests',
  },
  {
    group: 'storage',
    label: 'consistency-storage-workspace-scope',
    packageName: 'storage-durable-postgres',
    filter: 'workspace_scope_tests',
  },
  {
    group: 'api',
    label: 'consistency-api-model-definition-routes',
    packageName: 'api-server',
    testTarget: 'api_application',
    filter: 'model_definition_routes',
  },
  {
    group: 'api',
    label: 'consistency-api-runtime-model-routes',
    packageName: 'api-server',
    testTarget: 'api_application',
    filter: 'runtime_model_routes',
  },
  {
    group: 'api',
    label: 'consistency-api-workspace-routes',
    packageName: 'api-server',
    testTarget: 'api_identity',
    filter: 'workspace_routes',
  },
  {
    group: 'api',
    label: 'consistency-api-file-management-routes',
    packageName: 'api-server',
    testTarget: 'api_system_settings',
    filter: 'file_management_routes',
  },
  {
    group: 'api',
    label: 'consistency-api-file-management-documentation',
    packageName: 'api-server',
    testTarget: 'api_documentation',
    filter: 'file_management_routes',
  },
];
// Protects issue #916: image_llm routed media retry guidance, text-model fallback,
// and multimodal media preservation. Do not weaken, remove, or rename this gate
// without explicit user consent.
const IMAGE_LLM_VISION_GATE_TARGETS = [
  {
    label: 'cargo-test-image-llm-vision-control-plane-user-media-fallback',
    packageName: 'control-plane',
    exact: true,
    filter: 'orchestration_runtime::tests::media_compatibility::orchestration_runtime_textualizes_user_media_when_selected_model_is_not_multimodal',
  },
  {
    label: 'cargo-test-image-llm-vision-control-plane-multimodal-preserves-media',
    packageName: 'control-plane',
    exact: true,
    filter: 'orchestration_runtime::tests::media_compatibility::orchestration_runtime_keeps_user_media_when_configured_model_supports_multimodal',
  },
  {
    label: 'cargo-test-image-llm-vision-control-plane-routed-media-guidance',
    packageName: 'control-plane',
    exact: true,
    filter: 'orchestration_runtime::tests::media_compatibility::orchestration_runtime_projects_media_refs_in_routed_guidance_for_text_models',
  },
  {
    label: 'cargo-test-image-llm-vision-runtime-visible-media-tool',
    packageName: 'orchestration-runtime',
    filter: 'visible_internal_llm_tool_media',
  },
];

// Protects the official i18n bootstrap artifact and its frozen consumer provenance.
// These tests are database-free so they can block pull requests without the full API test shard.
const OFFICIAL_I18N_SEED_GATE_TARGETS = [
  {
    label: 'cargo-test-official-i18n-seed-integrity',
    packageName: 'api-server',
    testTarget: 'api_private_contracts',
    filter: 'ac_002_decodes_digest_verified_build_time_official_seed',
  },
  {
    label: 'cargo-test-official-i18n-seed-consumer-provenance',
    packageName: 'api-server',
    testTarget: 'api_private_contracts',
    filter: '_tests::dynamic_backend_consumer_inventory::',
  },
];

module.exports = {
  BACKEND_CONSISTENCY_GROUPS: ['control-runtime', 'storage', 'api'],
  BACKEND_CONSISTENCY_TARGETS,
  BACKEND_CI_TEST_SHARDS,
  BACKEND_RUNTIME_STORAGE_TEST_SHARDS,
  BACKEND_SHARDS,
  BACKEND_TEST_SHARDS,
  IMAGE_LLM_VISION_GATE_TARGETS,
  OFFICIAL_I18N_SEED_GATE_TARGETS,
};
