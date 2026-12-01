#!/usr/bin/env node
// The restore drill (#959, plan 22 row 14): NFR-AVA-004's daily backup, RPO
// and RTO, and NFR-SEC-009's encrypted archives, on the release images.
// `README.md`, "The restore drill", says how to run it and how to read it.
//
//   node drill.mjs          one drill, end to end, then everything it started removed
//   node drill.mjs down     removes what a drill left: its project and its tools container
//
// **The refusals come first** (`guard.mjs`): exit 2 before anything is built or
// started. Exit 1 is a failed check or a step that did not finish; 0 is a drill
// whose every check passed. **The RPO finding does not change the exit status**
// (AC9): it is read from the timer and stated.
//
// What it does, in order: reads the backup unit and the timer from the
// provisioner's text and checks them (AC3, AC4, AC9); starts the load stack's
// shape under its own project, seeds it and writes one object behind each
// attachment row (AC1, AC2); takes a backup by the unit's own command and
// settings (AC3); probes the pair (AC7); writes a canary, removes the stack
// with its volumes and restores onto an empty one, timing each phase (AC5,
// AC6, AC8). The record is `record.txt` and `record.json` in
// `.run/drill/<time>/`, which git ignores.

import { spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { cpus, freemem, tmpdir, totalmem } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { refusals } from './guard.mjs'
import { checkDataset, EXPECTED, seedDataset } from './seed/seed.mjs'

const HERE = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(HERE, '..')
const STAGING = join(ROOT, 'deploy/staging')
const PROVISIONER = join(STAGING, 'provision-ubuntu-24.sh')

/**
 * The restoring machine: Ubuntu 24.04 as the provisioner makes a host, less
 * the Docker daemon. Its `postgresql-16` gives `pg_dump` and `pg_restore` 16,
 * the `postgres` user `runuser` needs, and the `postgresql.service` the unit
 * requires, so `systemd-analyze verify` reads the unit as a host would.
 */
const TOOLS_BASE = 'ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b'
const TOOLS_PACKAGES = 'postgresql-16 age jq docker-cli curl ca-certificates systemd'

const OBJECT_BYTES = 20_480
/** Written into every seeded object and the last row before the backup (AC7). */
const MARKER = 'kelir-drill-plaintext-marker'
const RTO_SECONDS = 4 * 3600
const RPO_SECONDS = 24 * 3600
/** AC9's three copies of the timer: the delay, and the gap the reader must give. */
const READER_CASES = [
  ['0', 24 * 3600],
  ['15min', 24 * 3600 + 15 * 60],
  ['2h', 26 * 3600],
]

const hex = (bytes) => randomBytes(bytes).toString('hex')
const short = run('git', ['rev-parse', '--short', 'HEAD'], { cwd: ROOT }).trim()

const config = {
  project: process.env.KELIR_DRILL_PROJECT || 'kelir-drill',
  database: process.env.KELIR_DRILL_DATABASE || `kelir_drill_${hex(4)}`,
  // Never bound: Caddy is the one service that publishes ports, and the drill
  // does not start it. The compose file interpolates them all the same.
  ports: [Number(process.env.KELIR_DRILL_HTTP_PORT || 18099), Number(process.env.KELIR_DRILL_HTTPS_PORT || 18449)],
  imageTag: process.env.KELIR_DRILL_IMAGE_TAG || short,
}
const network = `${config.project}_default`
const toolsImage = `kelir-drill-tools:${config.imageTag}`
const toolsName = `${config.project}-tools`

// ---------------------------------------------------------------------------
// Running things
// ---------------------------------------------------------------------------

/** Runs a command to its end and returns its stdout; a failure is thrown. */
function run(command, args, options = {}) {
  const result = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 1 << 30, ...options })

  if (result.status !== 0) {
    const reason = (result.stderr || '').trim() || result.error || `exited ${result.status ?? result.signal}`

    throw new Error(`${command} ${args.slice(0, 5).join(' ')} …: ${reason}`)
  }

  return result.stdout ?? ''
}

const quiet = (command, args) => spawnSync(command, args, { encoding: 'utf8' })

let runDirectory = null
let identityDirectory = null

function composeArgs() {
  return [
    'compose', '-p', config.project, '--env-file', join(runDirectory, 'stack.env'),
    '-f', join(STAGING, 'docker-compose.staging.yml'), '-f', join(HERE, 'compose.overlay.yml'),
  ]
}

const compose = (...args) => run('docker', [...composeArgs(), ...args])

/** psql as the schema's owner, inside the project's PostgreSQL: `seed.mjs`'s shape. */
const psql = (sql, extra = []) =>
  run('docker', [...composeArgs(), 'exec', '-T', 'postgres', 'psql', '-U', 'kelir_load', '-d', config.database,
    '-v', 'ON_ERROR_STOP=1', '-qAt', ...extra], { input: sql })

let secrets = {}

/** A script in the tools container, which reaches the stack by service name. */
function tools(script, env = {}, input = undefined) {
  const names = Object.keys(env).flatMap((name) => ['-e', name])

  return run('docker', ['exec', '-i', ...names, toolsName, 'bash', '-euo', 'pipefail', '-c', script], {
    input,
    env: { ...process.env, ...env },
  })
}

function startTools() {
  run('docker', ['run', '-d', '--name', toolsName, '--network', network,
    '-v', '/var/run/docker.sock:/var/run/docker.sock',
    '-v', `${join(runDirectory, 'stack.env')}:/opt/kelir/.env:ro`,
    '-v', `${join(STAGING, 'docker-compose.staging.yml')}:/opt/kelir/docker-compose.staging.yml:ro`,
    '-v', `${join(STAGING, 'kelir-restore-objects.sh')}:/usr/local/bin/kelir-restore-objects:ro`,
    '-v', `${join(STAGING, 'encryption-at-rest.probe.sh')}:/usr/local/bin/encryption-at-rest.probe:ro`,
    '-v', `${join(runDirectory, 'backups')}:/var/backups/kelir:ro`,
    '-e', 'PGHOST=postgres', '-e', 'PGUSER=kelir_load', '-e', 'PGPASSWORD',
    toolsImage, 'sleep', 'infinity'], { env: { ...process.env, PGPASSWORD: secrets.KELIR_DB_PASSWORD } })
}

const removeTools = () => quiet('docker', ['rm', '-f', toolsName])

/** `mc` on the project's network, MinIO's pair in its environment only. */
function mc(script, input = undefined) {
  const image = mcImage()
  const pair = `http://${secrets.KELIR_MINIO_USER}:${secrets.KELIR_MINIO_PASSWORD}@minio:9000`

  return run('docker', ['run', '--rm', '-i', '--log-driver', 'none', '--network', network, '-e', 'MC_HOST_kelir',
    '--entrypoint', 'bash', image, '-euo', 'pipefail', '-c', script],
  { input, env: { ...process.env, MC_HOST_kelir: pair } })
}

const mcImage = () => readFileSync(join(STAGING, 'docker-compose.staging.yml'), 'utf8')
  .match(/ghcr\.io\/sujanto-gaws\/mc:\S+/)[0]

const pause = (ms) => new Promise((done) => setTimeout(done, ms))

async function until(what, seconds, probe) {
  for (let waited = 0; waited < seconds; waited += 1) {
    try {
      if (probe()) {
        return
      }
    } catch {
      // Not there yet is the normal state of this loop.
    }
    await pause(1_000)
  }
  throw new Error(`${what} did not happen within ${seconds} s`)
}

// ---------------------------------------------------------------------------
// The record
// ---------------------------------------------------------------------------

const record = { checks: [], phases: {}, findings: [] }
const lines = []
let failed = false

function say(text) {
  console.log(text)
  lines.push(text)
}

/** A check: recorded, printed, and a failure makes the exit 1. */
function check(name, ok, detail = '') {
  record.checks.push({ name, ok: Boolean(ok), detail })
  say(`  ${ok ? 'ok  ' : 'FAIL'}  ${name}${detail ? `: ${detail}` : ''}`)
  failed ||= !ok
  return Boolean(ok)
}

/** A check the drill cannot go on without. */
function must(name, ok, detail = '') {
  if (!check(name, ok, detail)) {
    throw new Error(`refused: ${name}`)
  }
}

const seconds = (ms) => Math.round(ms / 100) / 10
const span = (s) => `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min`

// ---------------------------------------------------------------------------
// The unit and the timer, from the provisioner's text (AC3, AC4, AC9)
// ---------------------------------------------------------------------------

/** The body of the heredoc that writes `path`, expanded with the provisioner's defaults. */
function heredoc(text, path) {
  const opening = text.split('\n').findIndex((line) => line.startsWith(`cat > ${path} <<`))
  if (opening < 0) {
    throw new Error(`the provisioner writes no ${path}`)
  }
  const quoted = text.split('\n')[opening].includes("<<'EOF'")
  const body = []
  for (const line of text.split('\n').slice(opening + 1)) {
    if (line === 'EOF') {
      break
    }
    body.push(line)
  }
  const defaults = Object.fromEntries(
    [...text.matchAll(/^(KELIR_[A-Z_]+)="\$\{\1:-([^}]*)\}"$/gm)].map(([, name, value]) => [name, value]),
  )

  return quoted ? body.join('\n') : body.join('\n').replace(/\$\{([A-Z_]+)\}/g, (_, name) => {
    if (!(name in defaults)) {
      throw new Error(`${path} names \${${name}}, which the provisioner gives no default`)
    }
    return defaults[name]
  })
}

/** One `Key=` line's values, in order. */
const settings = (unit, key) =>
  unit.split('\n').filter((line) => line.startsWith(`${key}=`)).map((line) => line.slice(key.length + 1))

/** What the provisioner installs where: `install … "${SCRIPT_DIR}/<file>" <path>`. */
function installed(text) {
  return Object.fromEntries(
    [...text.matchAll(/^install [^\n]*"\$\{SCRIPT_DIR\}\/([\w.-]+)" (\/\S+)$/gm)].map(([, file, path]) => [path, file]),
  )
}

/** Runs systemd's own readers in the tools image: the next elapses, and a span in µs. */
function systemdReads(onCalendar, delay) {
  const out = run('docker', ['run', '--rm', '-e', 'TZ=UTC', '-e', 'CALENDAR', '-e', 'DELAY', toolsImage, 'bash', '-c',
    'systemd-analyze calendar --iterations=3 "${CALENDAR}" && systemd-analyze timespan "${DELAY}"'],
  { env: { ...process.env, CALENDAR: onCalendar, DELAY: delay } })
  const elapses = [...out.matchAll(/(?:Next elapse|Iteration #\d+): \w+ (\d{4}-\d\d-\d\d \d\d:\d\d:\d\d) UTC/g)]
    .map(([, when]) => Date.parse(`${when.replace(' ', 'T')}Z`))
  const micros = Number(out.match(/μs: (\d+)/)?.[1])

  return { elapses, delaySeconds: micros / 1e6 }
}

/**
 * **The RPO reader** (AC9): the worst gap between two backups is the interval
 * between the timer's elapses plus the most `RandomizedDelaySec` can add.
 */
function worstCaseGap(timer) {
  const [onCalendar] = settings(timer, 'OnCalendar')
  const [delay = '0'] = settings(timer, 'RandomizedDelaySec')
  const { elapses, delaySeconds } = systemdReads(onCalendar, delay)
  const intervals = elapses.slice(1).map((at, index) => (at - elapses[index]) / 1000)

  return { onCalendar, delay, elapses, intervals, gap: Math.max(...intervals) + delaySeconds }
}

function readTimerAndUnit() {
  say('\n== The unit and the timer, read from provision-ubuntu-24.sh (AC3, AC4, AC9)')
  const text = readFileSync(PROVISIONER, 'utf8')
  const service = heredoc(text, '/etc/systemd/system/kelir-backup.service')
  const timer = heredoc(text, '/etc/systemd/system/kelir-backup.timer')
  const [execStart] = settings(service, 'ExecStart')
  const [command, ...args] = execStart.split(/\s+/)
  const environment = Object.fromEntries(settings(service, 'Environment').map((pair) => pair.split(/=(.*)/s).slice(0, 2)))
  const source = installed(text)[command]

  record.unit = { execStart, environment, user: settings(service, 'User')[0], installedFrom: source }
  must(`the unit's ExecStart is a command the provisioner installs from kelir-backup.sh`,
    source === 'kelir-backup.sh' && args.length === 0, `ExecStart=${execStart}, installed from ${source ?? 'nothing'}`)
  must('the unit runs as root', record.unit.user === 'root')
  check('the provisioner enables the timer: systemctl enable --now kelir-backup.timer',
    /^systemctl enable --now kelir-backup\.timer$/m.test(text))

  // Installed where the provisioner installs them, then read by systemd's own verifier.
  const verify = spawnSync('docker', ['run', '--rm', '-v', `${join(STAGING, 'kelir-backup.sh')}:/src/kelir-backup.sh:ro`,
    '-e', 'COMMAND', '-e', 'SERVICE', '-e', 'TIMER', toolsImage, 'bash', '-euo', 'pipefail', '-c',
    `install -D -m 0755 /src/kelir-backup.sh "\${COMMAND}"
     printf '%s\\n' "\${SERVICE}" > /etc/systemd/system/kelir-backup.service
     printf '%s\\n' "\${TIMER}" > /etc/systemd/system/kelir-backup.timer
     systemd-analyze verify /etc/systemd/system/kelir-backup.service /etc/systemd/system/kelir-backup.timer 2>&1`],
  { encoding: 'utf8', env: { ...process.env, COMMAND: command, SERVICE: service, TIMER: timer } })
  check('systemd-analyze verify accepts both units', verify.status === 0,
    `exit ${verify.status}${(verify.stdout + verify.stderr).trim() ? `: ${(verify.stdout + verify.stderr).trim()}` : ''}`)

  const reading = worstCaseGap(timer)
  record.timer = { text: timer, ...reading }
  check('the next three elapses are 24 h apart (daily)', reading.intervals.length === 2 &&
    reading.intervals.every((interval) => interval === 24 * 3600),
  reading.elapses.map((at) => new Date(at).toISOString()).join(', '))

  say('  The RPO reader, against copies of the timer with three delays')
  for (const [delay, expected] of READER_CASES) {
    const copy = timer.replace(/^RandomizedDelaySec=.*$/m, `RandomizedDelaySec=${delay}`)
    const { gap } = worstCaseGap(copy)
    check(`RandomizedDelaySec=${delay} reads as a worst case of ${span(expected)}`, gap === expected, `${gap} s`)
  }

  record.rpo = { worstCaseSeconds: reading.gap, targetSeconds: RPO_SECONDS }
  say(`  RPO, read from the timer: OnCalendar=${reading.onCalendar}, RandomizedDelaySec=${reading.delay}: ` +
    `worst-case gap ${reading.gap} s (${span(reading.gap)}) against ${RPO_SECONDS} s. Read, not measured.`)
  if (reading.gap > RPO_SECONDS) {
    record.findings.push(`NFR-AVA-004: the worst-case gap between two backups is ${span(reading.gap)} ` +
      `(${reading.gap} s), over the 24 h RPO, from OnCalendar=${reading.onCalendar} plus RandomizedDelaySec=${reading.delay}`)
  }

  return { service, environment, command }
}

// ---------------------------------------------------------------------------
// Provisioning: untimed, and named in the record
// ---------------------------------------------------------------------------

function buildImages() {
  if (quiet('docker', ['image', 'inspect', toolsImage]).status !== 0) {
    say(`  building ${toolsImage} from ${TOOLS_BASE}`)
    run('docker', ['build', '--quiet', '-t', toolsImage, '-'], {
      input: `FROM ${TOOLS_BASE}\nRUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ` +
        `--no-install-recommends ${TOOLS_PACKAGES} > /dev/null && rm -rf /var/lib/apt/lists/*\n`,
      stdio: ['pipe', 'ignore', 'pipe'],
    })
  }
  const backend = `kelir-backend:${config.imageTag}`
  if (quiet('docker', ['image', 'inspect', backend]).status !== 0) {
    say(`  building ${backend}`)
    run('docker', ['build', '-f', join(ROOT, 'deploy/docker/backend.Dockerfile'), '--build-arg',
      `KELIR_BUILD_SHA=${config.imageTag}`, '-t', backend, join(ROOT, 'kelir-backend')], { stdio: ['ignore', 'inherit', 'inherit'] })
  }
}

function writeStackEnv(storeKey) {
  const lines = {
    COMPOSE_PROJECT_NAME: config.project, KELIR_VERSION: config.imageTag, KELIR_APP_ENV: 'staging',
    KELIR_SITE_ADDRESS: ':80', KELIR_HTTP_PORT: config.ports[0], KELIR_HTTPS_PORT: config.ports[1],
    KELIR_PUBLIC_URL: 'http://127.0.0.1', KELIR_LOAD_DATABASE: config.database, ...secrets,
    KELIR_MINIO_KMS_SECRET_KEY: storeKey,
  }
  writeFileSync(join(runDirectory, 'stack.env'),
    `${Object.entries(lines).map(([key, value]) => `${key}=${value}`).join('\n')}\n`, { mode: 0o600 })
}

function machine() {
  const sh = (command) => quiet('bash', ['-c', command]).stdout?.trim()
  const toolsVersions = run('docker', ['run', '--rm', toolsImage, 'bash', '-c',
    'pg_dump --version; pg_restore --version; echo "age $(age --version)"; docker --version; systemd-analyze --version | head -1'])

  return {
    uname: sh('uname -a'), cpu: sh("lscpu | sed -n 's/^Model name: *//p'"), nproc: cpus().length,
    memoryBytes: totalmem(), freeMemoryBytes: freemem(), dockerServer: sh("docker version --format '{{.Server.Version}}'"),
    compose: sh('docker compose version --short'), node: process.version, tools: toolsVersions.trim().split('\n'),
  }
}

function images() {
  const named = compose('config', '--images').trim().split('\n').filter((image) => !image.startsWith('kelir-frontend'))
  return [...named, toolsImage].map((image) => {
    const id = quiet('docker', ['image', 'inspect', '--format', '{{.Id}}', image.replace(/:[^/@]+@/, '@')]).stdout?.trim()
    return `${image} ${id || '(not pulled)'}`
  })
}

// ---------------------------------------------------------------------------
// The stack and its data (AC1, AC2)
// ---------------------------------------------------------------------------

/** No host port for the database or the store, by compose and by `docker port`. */
function noHostPorts(when) {
  for (const service of ['postgres', 'minio']) {
    const id = compose('ps', '-q', service).trim()
    const published = run('docker', ['port', id]).trim()
    const listed = JSON.parse(compose('ps', '--format', 'json', service).trim().split('\n')[0] || '{}').Publishers || []
    check(`${when}: ${service} publishes no host port (docker port, docker compose ps)`,
      !published && listed.every((port) => !port.PublishedPort), published || 'none')
  }
}

async function waitForReady(seconds = 180) {
  await until('the backend answering /health/ready 200', seconds,
    () => tools('curl -fsS -o /dev/null http://backend:8080/health/ready || exit 1') === '')
}

/** Signs in as a seeded user and counts the documents the list reports (AC5). */
function documentTotal() {
  return Number(tools(`token="$(jq -n --arg p "$PASSWORD" '{username: "load-user-001", password: $p}' \\
      | curl -fsS -H 'Content-Type: application/json' -d @- http://backend:8080/api/v1/auth/login | jq -r .data.accessToken)"
    curl -fsS -H "Authorization: Bearer \${token}" 'http://backend:8080/api/v1/documents?page=1&pageSize=20' | jq -r .meta.total`,
  { PASSWORD: secrets.password }).trim())
}

/** One object of 20,480 bytes at each attachment's key, its sha256 into both rows (AC2). */
function seedObjects() {
  const keys = psql('SELECT storage_reference FROM attachments ORDER BY storage_reference;\n')
  const sums = mc(`mkdir -p /tmp/objects && cd /tmp/objects
    while IFS= read -r key; do
        mkdir -p "$(dirname "\${key}")"
        { printf 'kelir drill object %s %s\\n' "${MARKER}" "\${key}"; yes "\${key}" || true; } | head -c ${OBJECT_BYTES} > "\${key}"
        printf '%s %s\\n' "$(sha256sum < "\${key}" | cut -c1-64)" "\${key}"
    done
    mc cp --quiet --recursive --enc-s3 kelir/kelir /tmp/objects/ kelir/kelir/ > /dev/null`, keys)

  psql(`CREATE TEMP TABLE drill_sums (sum text, key text);
    COPY drill_sums FROM STDIN WITH (FORMAT text, DELIMITER ' ');
${sums.trim()}
\\.
    UPDATE attachments a SET checksum = 'sha256:' || s.sum FROM drill_sums s WHERE a.storage_reference = s.key;
    UPDATE attachment_versions v SET checksum = 'sha256:' || s.sum FROM drill_sums s WHERE v.storage_reference = s.key;\n`)
}

/** The store's figures: objects and bytes under `load/`, from its own listing. */
function storeFigures() {
  const listing = mc('mc ls --recursive --json kelir/kelir/load/').trim().split('\n').filter(Boolean).map(JSON.parse)
    .filter((entry) => entry.status === 'success' && entry.type === 'file')
  return { objects: listing.length, bytes: listing.reduce((sum, entry) => sum + entry.size, 0) }
}

/** The database's figures, and a sha256 over every attachment's checksums in id order. */
function databaseFigures() {
  const [documents, attachments, sha256Rows, fingerprint] = psql(`SELECT
      (SELECT count(*) FROM documents), (SELECT count(*) FROM attachments),
      (SELECT count(*) FROM attachments a JOIN attachment_versions v ON v.attachment_id = a.id
        WHERE a.checksum LIKE 'sha256:%' AND v.checksum = a.checksum),
      encode(sha256(convert_to((SELECT string_agg(a.id || ' ' || a.checksum || ' ' || v.checksum, E'\\n' ORDER BY a.id)
        FROM attachments a JOIN attachment_versions v ON v.attachment_id = a.id), 'UTF8')), 'hex');\n`).trim().split('|')
  return { documents: Number(documents), attachments: Number(attachments), sha256Rows: Number(sha256Rows), fingerprint }
}

const notification = (title) => `INSERT INTO notifications (id, tenant_id, recipient_user_id, notification_type, title, body,
    status, read_at) SELECT gen_random_uuid(), tenant_id, id, 'DRILL', '${title}', '${title} ${MARKER}', 'READ', now()
    FROM users WHERE username = 'load-user-001'
    RETURNING to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"');\n`

// ---------------------------------------------------------------------------
// The drill
// ---------------------------------------------------------------------------

async function drill() {
  const startedAt = new Date()
  runDirectory = join(HERE, '.run', 'drill', startedAt.toISOString().replace(/[:.]/g, '-'))
  mkdirSync(join(runDirectory, 'backups'), { recursive: true })
  record.command = `node load/drill.mjs`
  record.config = { ...config, network, toolsImage, startedAt }
  say(`Restore drill #959, ${startedAt.toISOString()}, project ${config.project}, database ${config.database}`)

  say('\n== Provisioning (untimed: image builds and pulls are not in the RTO)')
  buildImages()
  record.machine = machine()
  say(`  ${record.machine.uname}\n  ${record.machine.cpu}, ${record.machine.nproc} cpus, ${record.machine.memoryBytes} bytes`)
  record.machine.tools.forEach((line) => say(`  ${line}`))

  const unit = readTimerAndUnit()

  // The identity is kept apart from the stack and the run directory (AC5).
  identityDirectory = mkdtempSync(join(tmpdir(), 'kelir-drill-identity-'))
  const user = `${process.getuid()}:${process.getgid()}`
  run('docker', ['run', '--rm', '--user', user, '-v', `${identityDirectory}:/keep`, toolsImage,
    'age-keygen', '-o', '/keep/kelir-backup.key'], { stdio: 'ignore' })
  const recipient = run('docker', ['run', '--rm', '--user', user, '-v', `${identityDirectory}:/keep:ro`, toolsImage,
    'age-keygen', '-y', '/keep/kelir-backup.key']).trim()
  const secret = (bytes) => randomBytes(bytes).toString('base64')
  secrets = {
    KELIR_DB_PASSWORD: hex(24), KELIR_DB_APP_PASSWORD: hex(24), KELIR_JWT_SECRET: secret(36),
    KELIR_MINIO_USER: `drill-${hex(6)}`, KELIR_MINIO_PASSWORD: hex(24), KELIR_BACKUP_AGE_RECIPIENTS: recipient,
  }
  const sourceStoreKey = `kelir-store:${secret(32)}`
  writeStackEnv(sourceStoreKey)
  record.images = images()
  record.images.forEach((line) => say(`  image ${line}`))
  compose('pull', '--quiet', 'postgres', 'minio', 'minio-init', 'mailpit')

  say('\n== The source stack (AC1, AC2)')
  compose('up', '-d', 'backend', 'mailpit')
  startTools()
  noHostPorts('source')
  await until('the backend applying its migrations', 180, () => compose('logs', '--no-color', 'backend').includes('migrations applied'))
  secrets.password = randomBytes(18).toString('base64url')
  const seeded = seedDataset(psql, secrets.password, runDirectory)
  check(`seedDataset: all ${EXPECTED.length} EXPECTED counts`, seeded.checked === EXPECTED.length)
  compose('restart', 'backend')
  await waitForReady()
  check('tools reach the database by service name: pg_dump and the server are 16',
    /^16\./.test(tools('psql -X -tA -d postgres -c "SHOW server_version"').trim()),
    tools('psql -X -tA -d postgres -c "SHOW server_version"; pg_dump --version; pg_restore --version').trim().replace(/\n/g, '; '))

  seedObjects()
  const store = storeFigures()
  const source = { ...databaseFigures(), ...store }
  record.source = source
  say(`  source: ${JSON.stringify(source)}`)
  must('as many objects as attachment rows', source.objects === source.attachments && source.objects > 0,
    `${source.objects} objects, ${source.attachments} rows`)
  must('every attachment and version row holds the sha256 of its object', source.sha256Rows === source.attachments)
  must(`the objects hold ${source.attachments} × ${OBJECT_BYTES} bytes`, source.bytes === source.attachments * OBJECT_BYTES)
  must('checkDataset still passes', checkDataset(psql) === EXPECTED.length)

  say('\n== The backup, by the unit\'s own command and settings (AC3)')
  const lastRowAt = psql(notification('drill last row before the backup')).trim()
  const overrides = {
    KELIR_DB_NAME: [config.database, 'the drill\'s database'],
    KELIR_COMPOSE_PROJECT: [config.project, 'the drill\'s project, so its network and MinIO'],
    PGHOST: ['postgres', 'the drill\'s PostgreSQL, by service name'],
    PGUSER: ['kelir_load', 'the drill\'s schema owner, for pg_dump'],
    PGPASSWORD: ['(the drill\'s, from the environment)', 'the drill\'s schema owner'],
  }
  record.backupSettings = { unit: unit.environment, differing: Object.fromEntries(
    Object.entries(overrides).map(([name, [value, why]]) => [name, `${value}: ${why}; the unit: ${unit.environment[name] ?? 'unset'}`])),
  drillsOwn: { KELIR_BACKUP_AGE_RECIPIENTS: 'in /opt/kelir/.env, the drill\'s throwaway recipient' } }
  Object.entries(record.backupSettings.differing).forEach(([name, text]) => say(`  differs: ${name}=${text}`))
  say(`  as the unit: ${Object.entries(unit.environment).filter(([name]) => !(name in overrides))
    .map(([name, value]) => `${name}=${value}`).join(', ')}; ExecStart=${unit.command}, as root. The paths are ` +
    'mounts of the drill\'s env file, the repo\'s compose file, kelir-backup.sh and the run directory\'s backups/')
  const env = { ...unit.environment, ...Object.fromEntries(Object.entries(overrides).map(([name, [value]]) => [name, value])),
    PGPASSWORD: secrets.KELIR_DB_PASSWORD }
  const backupStart = Date.now()
  const backupLog = run('docker', ['run', '--rm', '--user', 'root', '--network', network,
    '-v', '/var/run/docker.sock:/var/run/docker.sock',
    '-v', `${join(STAGING, 'kelir-backup.sh')}:${unit.command}:ro`,
    '-v', `${join(runDirectory, 'stack.env')}:${unit.environment.KELIR_APP_DIR}/.env:ro`,
    '-v', `${join(STAGING, 'docker-compose.staging.yml')}:${unit.environment.KELIR_APP_DIR}/docker-compose.staging.yml:ro`,
    '-v', `${join(runDirectory, 'backups')}:${unit.environment.KELIR_BACKUP_DIR}`,
    ...Object.keys(env).flatMap((name) => ['-e', name]), toolsImage, unit.command],
  { env: { ...process.env, ...env } })
  const backupSeconds = seconds(Date.now() - backupStart)
  say(`  ${backupLog.trim()}`)
  const files = tools('cd /var/backups/kelir && stat -c "%n %s %U %a" kelir-*.age && stat -c "%n %U %a" .').trim().split('\n')
  const dump = files.find((line) => line.includes('.dump.age'))?.split(' ')[0]
  const objects = files.find((line) => line.includes('.objects.age'))?.split(' ')[0]
  const stamp = dump?.match(/kelir-(\d{8}T\d{6}Z)/)?.[1]
  record.backup = { stamp, files, wallSeconds: backupSeconds, lastRowAt }
  files.forEach((line) => say(`  ${line}`))
  must('one pair under one stamp', dump && objects === `kelir-${stamp}.objects.age`)
  say(`  stamp ${stamp}, wall time ${backupSeconds} s`)

  say('\n== The pair, by the probe\'s own checks (AC7, NFR-SEC-009)')
  tools('umask 077 && cat > /tmp/store.key', {}, `${sourceStoreKey}\n`)
  const probe = quiet('docker', ['exec', toolsName, 'encryption-at-rest.probe', 'archives',
    `/var/backups/kelir/${dump}`, `/var/backups/kelir/${objects}`, MARKER, '/tmp/store.key'])
  probe.stdout.trim().split('\n').forEach((line) => say(`  ${line}`))
  check('the probe\'s archives mode passes', probe.status === 0, (probe.stderr || '').trim())

  say('\n== The loss (AC5)')
  const canaryAt = psql(notification('drill canary after the backup')).trim()
  mc(`printf 'canary %s\\n' "${MARKER}" | mc pipe --quiet --enc-s3 kelir/kelir kelir/kelir/drill/canary > /dev/null`)
  removeTools()
  compose('down', '--volumes', '--remove-orphans')
  const lossAt = Date.now()
  const loss = { canaryAt, lossAt: new Date(lossAt).toISOString() }
  loss.windowSeconds = seconds(lossAt - Date.parse(`${stamp.replace(/(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)Z/, '$1-$2-$3T$4:$5:$6')}Z`))
  loss.canaryAgeSeconds = seconds(lossAt - Date.parse(canaryAt))
  record.loss = loss
  say(`  stack and volumes removed at ${loss.lossAt}: the RTO clock starts`)

  // ---- The RTO clock runs from here (AC8) ----
  const marks = [['loss', lossAt]]
  const mark = (phase) => marks.push([phase, Date.now()])

  writeStackEnv(`kelir-store:${secret(32)}`)
  compose('up', '-d', 'postgres', 'minio-init')
  startTools()
  await until('minio-init completing', 120, () => run('docker', ['wait', `${config.project}-minio-init-1`]).trim() === '0')
  await until('both roles in place', 120,
    () => tools('psql -X -tA -d postgres -c "SELECT count(*) FROM pg_roles WHERE rolname IN (\'kelir_load\', \'kelir_app\')"').trim() === '2')
  mark('the empty stack up, with a new store key and both roles')

  run('docker', ['cp', join(identityDirectory, 'kelir-backup.key'), `${toolsName}:/root/kelir-backup.key`])
  mark('the identity copied')

  tools(`psql -X -q -v ON_ERROR_STOP=1 -d postgres -c "DROP DATABASE \\"\${DB}\\"" -c "CREATE DATABASE \\"\${DB}\\" OWNER kelir_load"
    age --decrypt -i /root/kelir-backup.key "/var/backups/kelir/\${DUMP}" | pg_restore --no-owner --role=kelir_load -d "\${DB}"`,
  { DB: config.database, DUMP: dump })
  mark('the database restored')

  compose('up', '-d', 'backend', 'mailpit')
  await waitForReady()
  const total = documentTotal()
  mark('the backend ready, serving as kelir_app')

  const restoreLog = tools('KELIR_RESTORE_IDENTITY=/root/kelir-backup.key KELIR_COMPOSE_PROJECT="${PROJECT}" ' +
    'kelir-restore-objects "/var/backups/kelir/${OBJECTS}"', { PROJECT: config.project, OBJECTS: objects })
  mark('the store restored')

  say('\n== Verification (AC5, AC6)')
  say(`  ${restoreLog.trim()}`)
  check('/health/ready answered 200, and the list reports 10,000 documents', total === 10_000, `${total}`)
  let checked = 0
  try {
    checked = checkDataset(psql)
  } catch (error) {
    say(`  ${error.message}`)
  }
  check('checkDataset passes on the restored database', checked === EXPECTED.length, `${checked} of ${EXPECTED.length} counts`)
  const restored = { ...databaseFigures(), ...storeFigures() }
  record.restored = restored
  say(`  restored: ${JSON.stringify(restored)}`)
  check('the checksum fingerprint equals the source\'s', restored.fingerprint === source.fingerprint)
  check(`the store holds ${source.objects} objects and ${source.bytes} bytes`,
    restored.objects === source.objects && restored.bytes === source.bytes, `${restored.objects} objects, ${restored.bytes} bytes`)
  const expected = psql("SELECT substr(checksum, 8) || '  ' || storage_reference FROM attachments ORDER BY storage_reference;\n")
  const mismatches = mc(`mkdir -p /tmp/restored && cd /tmp/restored
    mc cp --quiet --recursive kelir/kelir/load/ /tmp/restored/load/ > /dev/null 2>&1 || true
    sha256sum --check --quiet 2>&1 || true`, expected).trim()
  check('the sha256 of every restored object equals its row\'s checksum', mismatches === '', mismatches.split('\n').slice(0, 5).join('; '))
  const downloads = tools(`token="$(jq -n --arg p "$PASSWORD" '{username: "load-user-001", password: $p}' \\
      | curl -fsS -H 'Content-Type: application/json' -d @- http://backend:8080/api/v1/auth/login | jq -r .data.accessToken)"
    while read -r document attachment sum; do
        if ! curl -fsS -o /tmp/download -H "Authorization: Bearer \${token}" \\
            "http://backend:8080/api/v1/documents/\${document}/attachments/\${attachment}" 2> /tmp/download.err; then
            echo "FAILED \${attachment} $(cat /tmp/download.err)"
        elif [[ "sha256:$(sha256sum < /tmp/download | cut -c1-64)" == "\${sum}" ]]; then
            echo "ok \${attachment}"
        else
            echo "MISMATCH \${attachment}"
        fi
    done`, { PASSWORD: secrets.password },
  psql('SELECT document_id, id, checksum FROM attachments ORDER BY id LIMIT 5;\n').replaceAll('|', ' ')).trim().split('\n')
  check('5 attachments downloaded through the API, each matching its row',
    downloads.length === 5 && downloads.every((line) => line.startsWith('ok ')), downloads.join('; '))
  const [canaryRows, lastRows] = psql(`SELECT
      (SELECT count(*) FROM notifications WHERE title = 'drill canary after the backup'),
      (SELECT count(*) FROM notifications WHERE title = 'drill last row before the backup');\n`).trim().split('|')
  check('the canary row is absent', canaryRows === '0', `${canaryRows} rows`)
  const canaryObject = mc('mc stat kelir/kelir/drill/canary > /dev/null 2>&1 && echo present || echo absent').trim()
  check('the canary object is absent', canaryObject === 'absent', canaryObject)
  check('the last row committed before the stamp is present', lastRows === '1', `${lastRows} rows`)
  noHostPorts('restored')
  mark('verification')
  // ---- The RTO clock stops here ----

  const end = marks.at(-1)[1]
  const phases = marks.slice(1).map(([phase, at], index) => [phase, seconds(at - marks[index][1])])
  const totalSeconds = seconds(end - lossAt)
  const sum = phases.reduce((acc, [, value]) => acc + value, 0)
  const storeSeconds = phases.find(([phase]) => phase === 'the store restored')?.[1]
  record.rto = { phases: Object.fromEntries(phases), totalSeconds, targetSeconds: RTO_SECONDS,
    headroomSeconds: Math.round((RTO_SECONDS - totalSeconds) * 10) / 10,
    store: { seconds: storeSeconds, objectsPerSecond: Math.round(source.objects / storeSeconds),
      megabytesPerSecond: Math.round(source.bytes / 1e6 / storeSeconds * 100) / 100 },
    excluded: ['provisioning the machine and the tools image', 'image builds and pulls', 'people\'s time: noticing the loss, ' +
      'deciding to restore, fetching the identity from where it is kept', 'the backup itself, and the AC7 probe'] }

  say('\n== RTO (AC8): machine time from the loss to the end of verification')
  phases.forEach(([phase, value]) => say(`  ${String(value).padStart(7)} s  ${phase}`))
  say(`  ${String(totalSeconds).padStart(7)} s  total, against ${RTO_SECONDS} s: ${record.rto.headroomSeconds} s of headroom`)
  check('the phases sum to the total within 1 s', Math.abs(sum - totalSeconds) <= 1, `${Math.round(sum * 10) / 10} s`)
  check(`the total is within the RTO, ${RTO_SECONDS} s`, totalSeconds <= RTO_SECONDS)
  say(`  the store: ${source.objects} objects, ${source.bytes} bytes in ${storeSeconds} s: ` +
    `${record.rto.store.objectsPerSecond} objects/s, ${record.rto.store.megabytesPerSecond} MB/s`)
  say(`  excluded: ${record.rto.excluded.join('; ')}`)

  say('\n== RPO (AC9)')
  say(`  worst case, read from the timer: ${record.rpo.worstCaseSeconds} s (${span(record.rpo.worstCaseSeconds)}); target ${RPO_SECONDS} s`)
  say(`  this drill's own loss window: ${loss.windowSeconds} s from the stamp to the loss; the canary was ` +
    `${loss.canaryAgeSeconds} s old. The drill does not claim to have measured 24 h.`)
  say('  "Installed and enabled on a host" is not shown: no host exists (D-9). The unit\'s ExecStart and ' +
    'Environment= ran in a tools container, as root.')
  record.findings.forEach((finding) => say(`  FINDING  ${finding}`))
}

function teardown() {
  if (process.env.KELIR_DRILL_KEEP === '1') {
    say(`\nKELIR_DRILL_KEEP=1: the stack is left up; \`node drill.mjs down\` removes it`)
    return
  }
  removeTools()
  if (runDirectory) {
    if (failed) {
      // What the backend said, for the record of a failed drill.
      const logs = quiet('docker', [...composeArgs(), 'logs', '--no-color', '--tail', '40', 'backend'])
      writeFileSync(join(runDirectory, 'backend-tail.log'), `${logs.stdout ?? ''}${logs.stderr ?? ''}`)
    }
    quiet('docker', [...composeArgs(), 'down', '--volumes', '--remove-orphans'])
    // The archives were written as root, as the unit writes them; they are
    // handed back to whoever ran the drill, still mode 600.
    quiet('docker', ['run', '--rm', '-v', `${join(runDirectory, 'backups')}:/b`, toolsImage, 'chown', '-R',
      `${process.getuid()}:${process.getgid()}`, '/b'])
  }
  if (identityDirectory) {
    rmSync(identityDirectory, { recursive: true, force: true })
  }
  // The stack's secrets are throwaway, and still not left lying about.
  if (runDirectory) {
    rmSync(join(runDirectory, 'stack.env'), { force: true })
  }
}

function listing(directory, prefix = '') {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name)
    const stats = statSync(path)
    const line = `${(stats.mode & 0o777).toString(8)} ${String(stats.size).padStart(10)} ${prefix}${entry.name}`
    return entry.isDirectory() ? [line, ...listing(path, `${prefix}${entry.name}/`)] : [line]
  })
}

async function main() {
  const [command] = process.argv.slice(2)
  const refused = refusals({ project: config.project, ports: config.ports, database: config.database })

  if (refused.length > 0) {
    console.error(`refused, before anything was started:\n  ${refused.join('\n  ')}`)
    process.exit(2)
  }
  if (command === 'down') {
    removeTools()
    run('docker', ['compose', '-p', config.project, 'down', '--volumes', '--remove-orphans'], { stdio: 'inherit' })
    return
  }
  if (command) {
    console.error('usage: node drill.mjs [down]')
    process.exit(2)
  }
  if (quiet('docker', ['ps', '-aq', '--filter', `label=com.docker.compose.project=${config.project}`]).stdout.trim()) {
    console.error(`a ${config.project} project already has containers: \`node drill.mjs down\` first`)
    process.exit(1)
  }

  try {
    await drill()
  } catch (error) {
    failed = true
    say(`\nFAIL  ${error.message}`)
  } finally {
    teardown()
  }
  if (runDirectory) {
    record.failed = failed
    record.runDirectory = listing(runDirectory)
    say(`\n== The run directory, ${runDirectory}`)
    record.runDirectory.forEach((line) => say(`  ${line}`))
    say(failed ? '\nthe drill FAILED' : '\nevery check passed')
    writeFileSync(join(runDirectory, 'record.json'), `${JSON.stringify(record, null, 2)}\n`)
    writeFileSync(join(runDirectory, 'record.txt'), `${lines.join('\n')}\n`)
  }
  process.exitCode = failed ? 1 : 0
}

await main()
