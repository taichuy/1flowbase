const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const SCRIPT_LABEL = '1flowbase-build-local-deploy-images';
const IMAGE_REPOSITORIES = {
  apiServer: 'ghcr.io/taichuy/1flowbase-api-server',
  web: 'ghcr.io/taichuy/1flowbase-web',
};

function getRepoRoot() {
  return path.resolve(__dirname, '..', '..', '..');
}

function usage(writeStdout = (text) => process.stdout.write(text)) {
  writeStdout(`Usage: node scripts/node/build-local-deploy-images.js

Builds the current API and web source into the image tags configured in deploy/docker/.env.
If deploy/docker/.env is missing, it is copied from deploy/docker/.env.example.
This command builds images only. It never starts or recreates Docker Compose services.
Proxy environment variables are forwarded to build steps. Local Linux loopback proxies
use host networking automatically; FLOWBASE_DOCKER_BUILD_NETWORK overrides the network.
`);
}

function ensureDeployEnv(deployDir) {
  const envPath = path.join(deployDir, '.env');
  if (fs.existsSync(envPath)) {
    return { created: false, envPath };
  }

  const examplePath = path.join(deployDir, '.env.example');
  if (!fs.existsSync(examplePath)) {
    throw new Error(`Missing deployment environment example: ${examplePath}`);
  }

  fs.copyFileSync(examplePath, envPath, fs.constants.COPYFILE_EXCL);
  return { created: true, envPath };
}

function parseEnvValue(source, key) {
  const escapedKey = key.replace(/[.*+?^${}()|[\]\\]/gu, '\\$&');
  const match = source.match(new RegExp(`^\\s*(?:export\\s+)?${escapedKey}\\s*=\\s*(.*?)\\s*$`, 'mu'));
  if (!match) {
    return null;
  }

  const value = match[1];
  if (
    value.length >= 2
    && ((value.startsWith('"') && value.endsWith('"'))
      || (value.startsWith("'") && value.endsWith("'")))
  ) {
    return value.slice(1, -1);
  }
  return value;
}

function assertImageTag(name, value) {
  if (!/^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$/u.test(value)) {
    throw new Error(`${name} is not a valid Docker image tag: ${JSON.stringify(value)}`);
  }
}

function readImageVersions(envPath) {
  const source = fs.readFileSync(envPath, 'utf8');
  const versions = {
    apiServer: parseEnvValue(source, 'FLOWBASE_API_SERVER_VERSION') || 'latest',
    web: parseEnvValue(source, 'FLOWBASE_WEB_VERSION') || 'latest',
  };

  assertImageTag('FLOWBASE_API_SERVER_VERSION', versions.apiServer);
  assertImageTag('FLOWBASE_WEB_VERSION', versions.web);
  return versions;
}

function defaultRunCommand(command, args, options = {}) {
  return spawnSync(command, args, {
    cwd: options.cwd,
    encoding: 'utf8',
    env: options.env || process.env,
    stdio: options.captureOutput ? ['ignore', 'pipe', 'pipe'] : 'inherit',
  });
}

function ensureCommandSuccess(label, result) {
  if (result.error) {
    throw new Error(`${label} failed: ${result.error.message}`);
  }
  if (result.status !== 0) {
    throw new Error(`${label} failed with exit code ${result.status ?? 1}`);
  }
}

function log(message, writeStdout = (text) => process.stdout.write(text)) {
  writeStdout(`[${SCRIPT_LABEL}] ${message}\n`);
}

function buildImage({
  buildArgs = [],
  dockerfile,
  image,
  repoRoot,
  runCommand,
  targetArch,
  targetOs,
  useBuildx,
  env,
  network,
}) {
  const args = useBuildx
    ? ['buildx', 'build', '--load', '--target', 'runtime']
    : [
      'build',
      '--target',
      'runtime',
      '--build-arg',
      `TARGETOS=${targetOs}`,
      '--build-arg',
      `TARGETARCH=${targetArch}`,
    ];
  for (const arg of buildArgs) {
    args.push('--build-arg', arg);
  }
  for (const name of ['HTTP_PROXY', 'HTTPS_PROXY', 'ALL_PROXY', 'NO_PROXY',
    'http_proxy', 'https_proxy', 'all_proxy', 'no_proxy']) {
    if (env[name]) args.push('--build-arg', name);
  }
  if (network) {
    args.push('--network', network);
    if (useBuildx && network === 'host') args.push('--allow', 'network.host');
  }
  args.push('-f', dockerfile, '-t', image, '.');

  const result = runCommand('docker', args, {
    cwd: repoRoot,
    env: { ...env, DOCKER_BUILDKIT: useBuildx ? '1' : '0' },
  });
  ensureCommandSuccess(`build ${image}`, result);
}

function resolveApiBootstrapBuildArgs({ repoRoot, runCommand, env, writeStdout }) {
  const dockerfilePath = path.join(repoRoot, 'docker', 'api-server.Dockerfile');
  if (!fs.existsSync(dockerfilePath)) return [];
  const dockerfile = fs.readFileSync(dockerfilePath, 'utf8');
  const readArg = (name) => dockerfile.match(new RegExp(`^ARG ${name}=(.+)$`, 'mu'))?.[1]?.trim();
  const pricingRepository = env.MODEL_PRICING_REPOSITORY?.trim() || readArg('MODEL_PRICING_REPOSITORY');
  const templateRepository = env.APPLICATION_TEMPLATE_REPOSITORY?.trim() || readArg('APPLICATION_TEMPLATE_REPOSITORY');
  if (!pricingRepository && !templateRepository) return [];

  const remoteCommits = new Map();
  const resolveRef = (envKey, repository) => {
    if (!repository) return '';
    const explicit = env[envKey]?.trim();
    if (explicit) {
      if (!/^[0-9a-f]{40}$/u.test(explicit)) {
        throw new Error(`${envKey} must be a lowercase 40-character commit SHA`);
      }
      return explicit;
    }
    if (remoteCommits.has(repository)) return remoteCommits.get(repository);
    const result = runCommand(
      'git',
      ['ls-remote', '--exit-code', `https://github.com/${repository}.git`, 'refs/heads/main'],
      { captureOutput: true, cwd: repoRoot, env },
    );
    const match = !result.error && result.status === 0
      ? String(result.stdout || '').match(/^([0-9a-f]{40})\s+refs\/heads\/main$/mu)
      : null;
    if (!match) {
      if (env.CI === 'true') {
        ensureCommandSuccess(`resolve ${repository} refs/heads/main`, result);
        throw new Error(`Cannot parse refs/heads/main SHA for ${repository}`);
      }
      log(`warning: could not query ${repository} refs/heads/main; falling back to Dockerfile snapshot`, writeStdout);
      remoteCommits.set(repository, '');
      return '';
    }
    log(`resolved ${repository} refs/heads/main -> ${match[1]}`, writeStdout);
    remoteCommits.set(repository, match[1]);
    return match[1];
  };

  const buildArgs = [];
  if (env.MODEL_PRICING_REPOSITORY?.trim()) buildArgs.push(`MODEL_PRICING_REPOSITORY=${pricingRepository}`);
  const pricingRef = resolveRef('MODEL_PRICING_REF', pricingRepository);
  if (pricingRef) buildArgs.push(`MODEL_PRICING_REF=${pricingRef}`);
  if (env.APPLICATION_TEMPLATE_REPOSITORY?.trim()) buildArgs.push(`APPLICATION_TEMPLATE_REPOSITORY=${templateRepository}`);
  const templateRef = resolveRef('APPLICATION_TEMPLATE_REF', templateRepository);
  if (templateRef) buildArgs.push(`APPLICATION_TEMPLATE_REF=${templateRef}`);
  return buildArgs;
}

function localDockerTarget() {
  const architectures = {
    arm64: 'arm64',
    x64: 'amd64',
  };
  const operatingSystems = {
    darwin: 'linux',
    linux: 'linux',
    win32: 'linux',
  };
  const targetArch = architectures[process.arch];
  const targetOs = operatingSystems[process.platform];

  if (!targetArch || !targetOs) {
    throw new Error(`Unsupported local Docker platform: ${process.platform}/${process.arch}`);
  }
  return { targetArch, targetOs };
}

function removeBuildKitRunMounts(source, sourcePath, { cargoJobs } = {}) {
  const lines = source.split('\n');
  const output = [];
  let removingMountPrefix = false;

  for (const line of lines) {
    const firstMount = line.match(/^(\s*)RUN\s+--mount=\S+\s+\\\s*$/u);
    if (firstMount) {
      output.push(`${firstMount[1]}RUN \\`);
      removingMountPrefix = true;
      continue;
    }
    if (removingMountPrefix && /^\s+--mount=\S+\s+\\\s*$/u.test(line)) {
      continue;
    }
    removingMountPrefix = false;
    output.push(line);
  }

  let transformed = output.join('\n');
  if (cargoJobs) {
    transformed = transformed.replace(
      /RUN \\\n(\s*)CARGO_TARGET_DIR=/u,
      `RUN cargo fetch --locked\n\nRUN \\\n$1CARGO_BUILD_JOBS=${cargoJobs} CARGO_TARGET_DIR=`,
    );
  }
  if (/(?:^|\s)--mount=/mu.test(transformed)) {
    throw new Error(`Cannot create legacy-compatible Dockerfile from ${sourcePath}`);
  }
  return transformed;
}

function recommendedCargoJobs({ cpuCount = os.cpus().length, totalMemory = os.totalmem() } = {}) {
  const memoryBoundJobs = Math.max(1, Math.floor(totalMemory / (6 * 1024 ** 3)));
  return Math.max(1, Math.min(cpuCount, memoryBoundJobs));
}

function createLegacyDockerfiles(repoRoot) {
  const tempRoot = path.join(repoRoot, 'tmp');
  fs.mkdirSync(tempRoot, { recursive: true });
  const tempDir = fs.mkdtempSync(path.join(tempRoot, 'local-deploy-images-'));
  const dockerfiles = {};

  for (const [component, filename] of Object.entries({
    apiServer: 'api-server.Dockerfile',
    web: 'web.Dockerfile',
  })) {
    const sourcePath = path.join(repoRoot, 'docker', filename);
    const targetPath = path.join(tempDir, filename);
    // Legacy Docker evaluates preceding stages even when runtime does not depend on them.
    // CI prebuilt stages require BuildKit named contexts that local source builds do not supply.
    const source = fs.readFileSync(sourcePath, 'utf8')
      .split(/(?=^FROM )/mu)
      .filter((stage) => !/^FROM \S+ AS runtime-prebuilt\s*$/mu.test(stage))
      .join('');
    const cargoJobs = component === 'apiServer' ? recommendedCargoJobs() : undefined;
    fs.writeFileSync(targetPath, removeBuildKitRunMounts(source, sourcePath, { cargoJobs }));
    dockerfiles[component] = targetPath;
  }

  return { dockerfiles, tempDir };
}

function runLocalDeployImageBuild({
  deployDir,
  env = process.env,
  repoRoot = getRepoRoot(),
  runCommand = defaultRunCommand,
  writeStdout = (text) => process.stdout.write(text),
} = {}) {
  const selectedDeployDir = deployDir || path.join(repoRoot, 'deploy', 'docker');
  const envResult = ensureDeployEnv(selectedDeployDir);
  const versions = readImageVersions(envResult.envPath);
  const images = {
    apiServer: `${IMAGE_REPOSITORIES.apiServer}:${versions.apiServer}`,
    web: `${IMAGE_REPOSITORIES.web}:${versions.web}`,
  };

  if (envResult.created) {
    log(`created ${path.relative(repoRoot, envResult.envPath)} from .env.example`, writeStdout);
  } else {
    log(`preserving existing ${path.relative(repoRoot, envResult.envPath)}`, writeStdout);
  }

  const buildxResult = runCommand('docker', ['buildx', 'version'], {
    captureOutput: true,
    cwd: repoRoot,
    env,
  });
  const useBuildx = !buildxResult.error && buildxResult.status === 0;
  log(
    `builder: ${useBuildx ? 'docker buildx build --load' : 'local Docker legacy builder without cache mounts'}`,
    writeStdout,
  );

  let network = env.FLOWBASE_DOCKER_BUILD_NETWORK;
  const loopbackProxy = ['HTTP_PROXY', 'HTTPS_PROXY', 'ALL_PROXY',
    'http_proxy', 'https_proxy', 'all_proxy'].some((name) => {
    if (!env[name]) return false;
    try {
      return ['localhost', '127.0.0.1', '[::1]'].includes(new URL(env[name]).hostname);
    } catch {
      return false;
    }
  });
  if (!network && loopbackProxy && process.platform === 'linux') {
    // A loopback proxy is reachable through host networking only on a local daemon.
    let endpoint = env.DOCKER_CONTEXT ? undefined : env.DOCKER_HOST;
    if (!endpoint) {
      const context = runCommand('docker', ['context', 'inspect', '--format', '{{.Endpoints.docker.Host}}'], {
        captureOutput: true, cwd: repoRoot, env,
      });
      ensureCommandSuccess('inspect Docker endpoint for local proxy', context);
      endpoint = context.stdout?.trim();
    }
    if (endpoint?.startsWith('unix://')) network = 'host';
  }
  if (network) log(`build network: ${network}`, writeStdout);

  const legacyFiles = useBuildx ? null : createLegacyDockerfiles(repoRoot);
  const dockerfiles = legacyFiles?.dockerfiles || {
    apiServer: 'docker/api-server.Dockerfile',
    web: 'docker/web.Dockerfile',
  };
  const target = localDockerTarget();
  if (!useBuildx) {
    log(`legacy Cargo compile jobs: ${recommendedCargoJobs()}`, writeStdout);
  }

  const apiBootstrapBuildArgs = resolveApiBootstrapBuildArgs({
    repoRoot,
    runCommand,
    env,
    writeStdout,
  });

  try {
    log(`building ${images.apiServer}`, writeStdout);
    buildImage({
      buildArgs: apiBootstrapBuildArgs,
      dockerfile: dockerfiles.apiServer,
      image: images.apiServer,
      repoRoot,
      runCommand,
      ...target,
      useBuildx,
      env,
      network,
    });

    log(`building ${images.web}`, writeStdout);
    buildImage({
      dockerfile: dockerfiles.web,
      image: images.web,
      repoRoot,
      runCommand,
      ...target,
      useBuildx,
      env,
      network,
    });
  } finally {
    if (legacyFiles) {
      fs.rmSync(legacyFiles.tempDir, { force: true, recursive: true });
    }
  }

  log('images built; run docker-compose up manually when ready', writeStdout);
  return 0;
}

function main(argv = [], deps = {}) {
  if (argv.includes('-h') || argv.includes('--help')) {
    usage(deps.writeStdout);
    return 0;
  }
  if (argv.length > 0) {
    throw new Error(`Unknown argument: ${argv[0]}`);
  }
  return runLocalDeployImageBuild(deps);
}

module.exports = {
  createLegacyDockerfiles,
  ensureDeployEnv,
  main,
  removeBuildKitRunMounts,
  readImageVersions,
  recommendedCargoJobs,
  runLocalDeployImageBuild,
  usage,
};
