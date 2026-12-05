#!/usr/bin/env node
'use strict';
// Resolve the latest upstream official bootstrap commits (or explicit overrides)
// so Docker images and all native packages consume one consistent snapshot.
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const COMMIT_SHA_PATTERN = /^[0-9a-f]{40}$/;

function run(program, args, options = {}) {
  const result = spawnSync(program, args, { stdio: 'inherit', ...options });
  if (result.error || result.status !== 0) throw result.error || new Error(`${program} failed (${result.status})`);
  return result.stdout;
}

function defaultRunText(program, args, options = {}) {
  const result = spawnSync(program, args, {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
    timeout: 30000,
    ...options,
  });
  if (result.error || result.status !== 0) {
    const detail = (result.stderr || result.error?.message || '').trim();
    throw new Error(`${program} ${args.join(' ')} failed (${result.status ?? 'error'})${detail ? `: ${detail}` : ''}`);
  }
  return result.stdout;
}

function assertCommitSha(label, value) {
  if (!COMMIT_SHA_PATTERN.test(value)) {
    throw new Error(`${label} must be a lowercase 40-character commit SHA, got: ${JSON.stringify(value)}`);
  }
  return value;
}

function readDockerfileBootstrapDefaults(repoRoot) {
  const dockerfile = fs.readFileSync(path.join(repoRoot, 'docker/api-server.Dockerfile'), 'utf8');
  const arg = (name) => {
    const value = dockerfile.match(new RegExp(`^ARG ${name}=(.+)$`, 'm'))?.[1]?.trim();
    if (!value) throw new Error(`Missing Docker bootstrap pin: ${name}`);
    return value;
  };
  return {
    pricingRepository: arg('MODEL_PRICING_REPOSITORY'),
    pricingFallbackRef: assertCommitSha('Dockerfile MODEL_PRICING_REF', arg('MODEL_PRICING_REF')),
    templateRepository: arg('APPLICATION_TEMPLATE_REPOSITORY'),
    templateFallbackRef: assertCommitSha('Dockerfile APPLICATION_TEMPLATE_REF', arg('APPLICATION_TEMPLATE_REF')),
  };
}

function resolveRemoteHeadCommit(repository, { env = process.env, runCommand = defaultRunText } = {}) {
  if (!/^[A-Za-z0-9._/-]+$/.test(repository)) {
    throw new Error(`Invalid official repository: ${JSON.stringify(repository)}`);
  }
  const output = runCommand(
    'git',
    ['ls-remote', '--exit-code', `https://github.com/${repository}.git`, 'refs/heads/main'],
    { env },
  );
  const match = String(output).match(/^([0-9a-f]{40})\s+refs\/heads\/main$/m);
  if (!match) {
    throw new Error(`Cannot parse refs/heads/main commit SHA from git ls-remote for ${repository}`);
  }
  return match[1];
}

function resolveBootstrapReferences({
  repoRoot = path.resolve(__dirname, '../../..'),
  env = process.env,
  localRepository,
  runCommand = defaultRunText,
} = {}) {
  const defaults = readDockerfileBootstrapDefaults(repoRoot);
  const pricingRepository = env.MODEL_PRICING_REPOSITORY?.trim() || defaults.pricingRepository;
  const templateRepository = env.APPLICATION_TEMPLATE_REPOSITORY?.trim() || defaults.templateRepository;
  let pricingRef = env.MODEL_PRICING_REF?.trim()
    ? assertCommitSha('MODEL_PRICING_REF', env.MODEL_PRICING_REF.trim())
    : '';
  let templateRef = env.APPLICATION_TEMPLATE_REF?.trim()
    ? assertCommitSha('APPLICATION_TEMPLATE_REF', env.APPLICATION_TEMPLATE_REF.trim())
    : '';

  if (localRepository && (!pricingRef || !templateRef)) {
    const resolvedLocal = path.resolve(localRepository);
    const localHead = assertCommitSha(
      'local repository HEAD',
      runCommand('git', ['-C', resolvedLocal, 'rev-parse', 'HEAD'], { env }).trim(),
    );
    if (!pricingRef) pricingRef = localHead;
    if (!templateRef) templateRef = localHead;
  }

  const remoteCache = new Map();
  const latestOf = (repository) => {
    if (!remoteCache.has(repository)) {
      remoteCache.set(repository, resolveRemoteHeadCommit(repository, { env, runCommand }));
    }
    return remoteCache.get(repository);
  };

  if (!pricingRef) pricingRef = latestOf(pricingRepository);
  if (!templateRef) templateRef = latestOf(templateRepository);

  return { pricingRepository, pricingRef, templateRepository, templateRef };
}

function prepareResources(output, localRepository, options = {}) {
  if (!output || String(output).startsWith('-')) {
    throw new Error('Usage: node scripts/node/native-release/resources.js <output-dir> [local-repository] | --resolve-github-output');
  }
  const repoRoot = options.repoRoot || path.resolve(__dirname, '../../..');
  const env = { ...(options.env || process.env) };
  output = path.resolve(output);
  if (fs.existsSync(output)) throw new Error('Bootstrap output already exists');
  const { pricingRepository, pricingRef, templateRepository, templateRef } = resolveBootstrapReferences({
    repoRoot,
    env,
    localRepository,
    runCommand: options.runCommand,
  });
  fs.mkdirSync(output, { recursive: true });
  if (localRepository) {
    localRepository = path.resolve(localRepository);
    run('git', ['-C', localRepository, 'cat-file', '-e', pricingRef]);
    run('git', ['-C', localRepository, 'cat-file', '-e', templateRef]);
    env.GIT_CONFIG_COUNT = '1';
    env.GIT_CONFIG_KEY_0 = `url.${localRepository}/.insteadOf`;
    env.GIT_CONFIG_VALUE_0 = `https://github.com/${pricingRepository}.git`;
  }
  run('sh', [path.join(repoRoot, 'scripts/shell/package-model-pricing-bootstrap.sh'), pricingRepository, pricingRef, path.join(output, 'model-pricing')], { env });
  run('sh', [path.join(repoRoot, 'scripts/shell/package-application-templates.sh'), localRepository || templateRepository, templateRef, path.join(output, 'application-templates')], { env });
  // Local archive preparation uses the exact local tree; keep portable source provenance.
  if (localRepository) {
    const receiptPath = path.join(output, 'application-templates/receipt.json');
    const receipt = JSON.parse(fs.readFileSync(receiptPath, 'utf8'));
    receipt.repository = templateRepository;
    receipt.published_download_verified = false;
    fs.writeFileSync(receiptPath, JSON.stringify(receipt, null, 2) + '\n');
  }
  return output;
}

if (require.main === module) {
  try {
    if (process.argv[2] === '--resolve-github-output') {
      const resolved = resolveBootstrapReferences();
      const lines = [
        `pricing_repository=${resolved.pricingRepository}`,
        `pricing_commit=${resolved.pricingRef}`,
        `template_repository=${resolved.templateRepository}`,
        `template_commit=${resolved.templateRef}`,
      ].join('\n') + '\n';
      if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, lines);
      process.stdout.write(lines);
    } else {
      console.log(prepareResources(process.argv[2], process.argv[3]));
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

module.exports = { prepareResources, resolveBootstrapReferences, resolveRemoteHeadCommit };
