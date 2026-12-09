// The harness's arithmetic, refusals and log control, which need no stack:
// `node --test`.
//
// AC6's P95 is defined to the position, AC5's refusals are the only thing
// between a mistyped variable and a real database, and a log nobody captured
// must never read as a log with nothing in it, so all three are held here.

import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'

import { portOf, refusals } from './guard.mjs'
import { backgroundLoad, k6UserArgs, liveReaders, machineCapture } from './host.mjs'
import {
  describe,
  nearestRank,
  parseConsole,
  parsePoolSample,
  readBackendLog,
  summarize,
} from './report.mjs'
import { compareCounts, EXPECTED, STATUS_COUNTS } from './seed/seed.mjs'

const clean = { project: 'kelir-load', ports: [18097, 18447], database: 'kelir_load_ab12cd34' }

test('P95 of 30 samples is the 29th, as AC6 states', () => {
  const samples = Array.from({ length: 30 }, (_, index) => 30 - index)

  assert.equal(nearestRank(samples, 95), 29)
})

test('nearest-rank takes ceil(0.95 n), at the boundaries too', () => {
  const ascending = (n) => Array.from({ length: n }, (_, index) => index + 1)

  assert.equal(nearestRank(ascending(1), 95), 1)
  assert.equal(nearestRank(ascending(20), 95), 19)
  assert.equal(nearestRank(ascending(21), 95), 20)
  assert.equal(nearestRank(ascending(1000), 95), 950)
  assert.equal(nearestRank(ascending(1001), 95), 951)
})

test('describe gives n, p50, p95 and max, and survives no samples', () => {
  assert.deepEqual(describe([3, 1, 2]), { n: 3, p50: 2, p95: 3, max: 3 })
  assert.deepEqual(describe([]), { n: 0 })
})

test('a run is refused on the three things AC5 names, and on nothing else', () => {
  assert.deepEqual(refusals(clean), [])
  assert.equal(refusals({ ...clean, project: 'kelir-staging' }).length, 1)
  assert.equal(refusals({ ...clean, project: 'KELIR-STAGING ' }).length, 1)
  assert.equal(refusals({ ...clean, ports: [8090, 18447] }).length, 1)
  assert.equal(refusals({ ...clean, ports: [18097, '8090'] }).length, 1)
  assert.equal(refusals({ ...clean, database: 'kelir' }).length, 1)
  assert.equal(refusals({ ...clean, database: 'kelir_dev' }).length, 1)
  assert.equal(refusals({ ...clean, database: ' Kelir_Dev' }).length, 1)
  assert.equal(
    refusals({ project: 'kelir-staging', ports: [8090], database: 'kelir' }).length,
    3,
  )
})

test('the port of a base URL is read, default ports included', () => {
  assert.equal(portOf('http://127.0.0.1:8090/'), '8090')
  assert.equal(portOf('http://caddy'), 80)
  assert.equal(portOf('https://kelir.example'), 443)
})

test('the status table is AC3 and sums to 10,000', () => {
  const total = Object.values(STATUS_COUNTS).reduce((sum, count) => sum + count, 0)

  assert.equal(total, 10_000)
  assert.equal(STATUS_COUNTS.DRAFT, 3_000)
  assert.equal(STATUS_COUNTS.SUBMITTED, 1_000)
  assert.equal(STATUS_COUNTS.IN_REVIEW, 2_000)
  assert.equal(STATUS_COUNTS.APPROVED, 2_000)
})

test('one wrong count is named, and the right ones are silent', () => {
  const right = EXPECTED.map(([, expected]) => String(expected))

  assert.deepEqual(compareCounts(right), [])

  const wrong = [...right]

  wrong[EXPECTED.findIndex(([name]) => name === 'documents')] = '9999'

  assert.deepEqual(compareCounts(wrong), ['documents: 9999, expected 10000'])
  assert.equal(compareCounts(right.slice(1)).length, 1)
})

test('console lines are read back as samples, sign-ins, refusals and statuses', () => {
  const parsed = parseConsole(
    [
      'time="t" level=info msg="L,1,1000,64,200" source=console',
      'time="t" level=info msg="S,list,2000,31,8842" source=console',
      'time="t" level=info msg="E,document,500,3000,7" source=console',
      'time="t" level=info msg="T,7,200:9 500:1" source=console',
    ].join('\n'),
  )

  assert.deepEqual(parsed.samples.list, [{ at: 2000, ms: 31, bytes: 8842 }])
  assert.deepEqual(parsed.signIns, [{ vu: 1, at: 1000, ms: 64, status: 200 }])
  assert.deepEqual(parsed.refused, [{ name: 'document', status: 500, at: 3000, vu: 7 }])
  assert.deepEqual(parsed.statuses, { 200: 9, 500: 1 })
})

const START_MS = Date.parse('2026-11-02T06:00:00.000Z')
const logRun = {
  mode: 'target',
  startMs: START_MS,
  windowMs: 300_000,
  clockOffsetMs: 0,
  exitCodes: [],
  control: { atMs: START_MS + 400_000, statuses: { 200: 16, 500: 20 } },
}

/** A line as `watchBackend` keeps it, with the subscriber's colours in. */
const logged = (offsetMs, level, text, stream = 'stdout') =>
  `${stream} ${new Date(START_MS + offsetMs).toISOString().replace('Z', '123456Z')} ` +
  `\u001b[2m2026-11-02T06:00:00.000000Z\u001b[0m ${level} \u001b[2mkelir\u001b[0m\u001b[2m:\u001b[0m ${text}`
const INFO = '\u001b[32m INFO\u001b[0m'
const WARN = '\u001b[33m WARN\u001b[0m'
const ERROR = '\u001b[31mERROR\u001b[0m'
const PASSING_CONTROL = [
  logged(-60_000, INFO, 'listening'),
  logged(401_000, WARN, 'slow statement: execution time exceeded alert threshold'),
  logged(402_000, WARN, 'acquired connection, but time to acquire exceeded slow threshold'),
  logged(403_000, ERROR, 'request failed with an internal error error=pool timed out'),
]

test('an empty log fails its control, so no count in it can read as zero', () => {
  const reading = readBackendLog('', logRun)

  assert.equal(reading.capturedLines, 0)
  assert.equal(reading.control.passed, false)
  assert.ok(reading.control.missing.includes('no startup line'))
  assert.ok(reading.control.missing.includes('no provoked slow acquire'))
})

test('a run with an empty log is void, and one with a passing control is not', () => {
  const directory = mkdtempSync(join(tmpdir(), 'kelir-load-'))
  const reasonsWith = (log) => {
    writeFileSync(join(directory, 'backend.log'), log)

    return summarize(directory).voidReasons.filter((reason) => /log/.test(reason))
  }

  try {
    writeFileSync(join(directory, 'run.json'), JSON.stringify(logRun))
    writeFileSync(join(directory, 'k6-console.log'), '')

    assert.equal(reasonsWith('').length, 2)
    assert.deepEqual(reasonsWith(PASSING_CONTROL.join('\n')), [])
  } finally {
    rmSync(directory, { recursive: true })
  }
})

test('a control missing any one provoked line fails, naming the line', () => {
  for (const index of [1, 2, 3]) {
    const log = PASSING_CONTROL.filter((_, line) => line !== index).join('\n')
    const reading = readBackendLog(log, logRun)

    assert.equal(reading.control.passed, false)
    assert.ok(reading.control.missing.length >= 1)
  }

  assert.equal(readBackendLog(PASSING_CONTROL.join('\n'), logRun).control.passed, true)
})

test('a run with no control recorded fails, whatever the log holds', () => {
  const { control, ...withoutOne } = logRun

  assert.ok(control)
  assert.deepEqual(readBackendLog(PASSING_CONTROL.join('\n'), withoutOne).control.missing, [
    'this run provoked nothing',
  ])
})

test('the provoked lines are not counted as the run\'s, and a coloured ERROR is', () => {
  const reading = readBackendLog(
    [
      ...PASSING_CONTROL,
      logged(60_000, ERROR, 'request failed with an internal error'),
      logged(61_000, WARN, 'slow statement: execution time exceeded alert threshold'),
      logged(62_000, INFO, 'a statement mentioning ERROR and WARN is no error'),
      logged(63_000, INFO, "thread 'main' panicked at src/main.rs:1:1", 'stderr'),
    ].join('\n'),
    logRun,
  )

  assert.equal(reading.capturedLines, 8)
  assert.deepEqual(reading.streams, { stdout: 7, stderr: 1 })
  assert.equal(reading.measured.lines, 4)
  assert.equal(reading.measured.errorLines, 1)
  assert.equal(reading.measured.warnLines, 1)
  assert.equal(reading.measured.slowStatements, 1)
  assert.equal(reading.measured.slowAcquire, 0)
  assert.equal(reading.measured.panics, 1)
  assert.equal(reading.control.provoked.lines, 3)
})

test('a pool sample keeps its numbers, and the sessions a comma would split', () => {
  assert.deepEqual(parsePoolSample('1000,6,1,0,0'), {
    at: 1000,
    open: 6,
    active: 1,
    inCheck: 0,
    waiting: 0,
    local: 0,
    sessions: [],
  })
  assert.equal(parsePoolSample('1000,6,1,0,0,0,').sessions.length, 0)

  const sample = parsePoolSample(
    '1000,11,3,1,0,1,[{"pid": 7, "query": "SELECT a, b", "client_addr": null}]',
  )

  assert.equal(sample.open, 11)
  assert.equal(sample.local, 1)
  assert.equal(sample.sessions[0].query, 'SELECT a, b')
  assert.equal(parsePoolSample('not a sample'), null)
})

// The release run's findings on 2026-12-08 (#1086, #1089).

test('on Linux k6 runs as whoever owns the run directory, elsewhere as its image says (#1086)', () => {
  assert.deepEqual(k6UserArgs({ platform: 'linux', uid: 1000, gid: 1001 }), ['--user', '1000:1001'])
  assert.deepEqual(k6UserArgs({ platform: 'win32' }), [])
  assert.deepEqual(k6UserArgs({ platform: 'darwin', uid: 501, gid: 20 }), [])
})

test('a run k6 wrote nothing for is void and names the file, and does not throw (#1086)', () => {
  const directory = mkdtempSync(join(tmpdir(), 'kelir-load-'))

  try {
    writeFileSync(join(directory, 'run.json'), JSON.stringify({ ...logRun, exitCodes: [{ name: 'k6', code: 255 }] }))
    writeFileSync(join(directory, 'backend.log'), PASSING_CONTROL.join('\n'))

    const summary = summarize(directory)

    assert.equal(summary.void, true)
    assert.ok(summary.voidReasons.includes('k6 wrote no k6-console.log, and k6\'s own output says why'), summary.voidReasons.join('\n'))
    assert.ok(summary.voidReasons.includes('k6 wrote no k6-summary.json, and k6\'s own output says why'))
    assert.ok(summary.voidReasons.includes('k6 exited 255'))
  } finally {
    rmSync(directory, { recursive: true })
  }
})

const LSCPU = `Architecture:                            x86_64
CPU(s):                                  4
On-line CPU(s) list:                     0-3
Model name:                              Intel(R) Core(TM) i7-6500U CPU @ 2.50GHz
Thread(s) per core:                      2
`

/** Readers that answer as this Linux host does, and record what was asked. */
function linuxHost(overrides = {}) {
  const asked = []
  const files = {
    '/proc/meminfo': 'MemTotal:       16314276 kB\nMemFree:         1234567 kB\n',
    '/etc/os-release': 'NAME="Ubuntu"\nPRETTY_NAME="Ubuntu 24.04.3 LTS"\n',
    '/proc/sys/kernel/osrelease': '7.0.0-43-generic\n',
    '/proc/loadavg': '0.52 0.61 0.70 1/812 4242\n',
    '/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor': 'powersave\n',
    '/sys/class/power_supply/AC/online': '1\n',
    ...overrides.files,
  }
  const commands = {
    lscpu: LSCPU,
    'vmstat 1 5': 'procs ---memory--- \n r  b   swpd   free\n 1  0      0 812345\n',
    'ps -eo pid,comm,pcpu,cputime --sort=-pcpu': '  PID COMMAND %CPU TIME\n  42 node 12.5 00:01:02\n',
    ...overrides.commands,
  }

  return {
    asked,
    read: {
      powershell: (command) => (asked.push(`powershell ${command}`), 'from Windows'),
      docker: (...args) => (asked.push(`docker ${args[0]}`), `docker ${args[0]}`),
      file: (path) => (asked.push(path), files[path]),
      dir: (path) => (asked.push(path), path === '/sys/class/power_supply' ? ['AC', 'BAT0'] : undefined),
      command: (command, args = []) => {
        const line = [command, ...args].join(' ')

        asked.push(line)

        return commands[line]
      },
    },
  }
}

test('the machine is read on Linux from /proc, lscpu and os-release (#1089)', () => {
  const { read, asked } = linuxHost()
  const machine = machineCapture({ platform: 'linux', read, k6Image: 'k6@sha256:x' })

  assert.equal(machine.readFrom, 'Linux: /proc, /sys, lscpu and /etc/os-release')
  assert.equal(machine.cpu, 'Intel(R) Core(TM) i7-6500U CPU @ 2.50GHz')
  assert.equal(machine.logicalCores, '4')
  assert.equal(machine.ramBytes, String(16314276 * 1024))
  assert.equal(machine.osBuild, 'Ubuntu 24.04.3 LTS, kernel 7.0.0-43-generic')
  assert.equal(machine.loadAverage, '0.52 0.61 0.70')
  assert.equal(machine.cpuGovernor, 'powersave')
  assert.equal(machine.powerLine, 'AC online')
  assert.equal(machine.dockerEngine, 'docker version')
  assert.equal(machine.k6, 'k6@sha256:x')
  assert.deepEqual(machine.unread, [])
  assert.ok(!asked.some((question) => question.startsWith('powershell')))
})

test('a Linux reading that comes back empty is named, not left undefined (#1089)', () => {
  const { read } = linuxHost({ files: { '/proc/meminfo': undefined }, commands: { lscpu: undefined } })
  const machine = machineCapture({ platform: 'linux', read })

  assert.equal(machine.cpu, null)
  assert.equal(machine.ramBytes, null)
  assert.deepEqual(machine.unread, ['cpu', 'logicalCores', 'ramBytes'])
})

test('on neither Windows nor Linux the host is read for nothing, and says so (#1089)', () => {
  const { read, asked } = linuxHost()
  const machine = machineCapture({ platform: 'darwin', read })

  assert.equal(machine.readFrom, 'nothing: the host is darwin, and only Windows and Linux are read')
  assert.equal(machine.cpu, null)
  assert.ok(machine.unread.includes('cpu'))
  assert.ok(!asked.some((question) => question.startsWith('powershell') || question.startsWith('/')))
  assert.match(backgroundLoad({ platform: 'darwin', read }), /Host: read nothing: the host is darwin/)
})

test('the background load is read on Linux with vmstat and ps, and a missing one is named (#1089)', () => {
  const { read } = linuxHost()
  const text = backgroundLoad({ platform: 'linux', read })

  assert.match(text, /^docker stats/)
  assert.match(text, /Host: vmstat 1 5, then the busiest processes\n/)
  assert.match(text, / 1 {2}0 {6}0 812345/)
  assert.match(text, /42 node 12\.5/)

  const bare = linuxHost({ commands: { 'vmstat 1 5': undefined } })

  assert.match(backgroundLoad({ platform: 'linux', read: bare.read }), /vmstat: read nothing/)
})

// test-engineer's B20 campaign (plan 23 §4 gate 6): mutations the fix's own
// tests let through, each seen red against the mutation and green against the fix.

test('k6 runs as its image says where the user cannot be read (#1086 criterion 3)', () => {
  const { getuid, getgid } = process

  // A default parameter takes `undefined` as "not given", so the reader itself is removed.
  process.getuid = undefined
  process.getgid = undefined

  try {
    assert.deepEqual(k6UserArgs({ platform: 'linux' }), [])
  } finally {
    process.getuid = getuid
    process.getgid = getgid
  }
})

test('run.mjs passes the k6 user to k6\'s docker run, and records a void run VOID (#1086 criteria 1, 7)', () => {
  // `run.mjs` runs on import, so its wiring is read from its text.
  const source = readFileSync(new URL('./run.mjs', import.meta.url), 'utf8')
  const k6Run = source.slice(source.indexOf("`${config.project}-k6`"), source.indexOf('K6_IMAGE,', source.indexOf("`${config.project}-k6`")))

  assert.match(k6Run, /\.\.\.k6UserArgs\(\)/)
  assert.match(source, /`\$\{directory\}\\t\$\{summary\.void \? 'VOID' : 'valid'\}\\n`/)
})

test('a run missing only one k6 output is void for that file alone (#1086 criterion 5)', () => {
  const directory = mkdtempSync(join(tmpdir(), 'kelir-load-'))

  try {
    writeFileSync(join(directory, 'run.json'), JSON.stringify(logRun))
    writeFileSync(join(directory, 'backend.log'), PASSING_CONTROL.join('\n'))
    writeFileSync(join(directory, 'k6-console.log'), '')

    const reasons = summarize(directory).voidReasons.filter((reason) => reason.startsWith('k6 wrote no'))

    assert.deepEqual(reasons, ['k6 wrote no k6-summary.json, and k6\'s own output says why'])
  } finally {
    rmSync(directory, { recursive: true })
  }
})

/** Readers that answer as a Windows host with Docker Desktop does, and record what was asked. */
function windowsReaders() {
  const asked = []

  return {
    asked,
    read: {
      powershell: (command) => (asked.push(`powershell ${command}`), `ps:${command}`),
      docker: (...args) => (asked.push(`docker ${args.join(' ')}`), `docker ${args[0]}`),
      file: (path) => (asked.push(path), 'from a file'),
      dir: (path) => (asked.push(path), ['AC']),
      command: (command) => (asked.push(command), 'from a command'),
    },
  }
}

test('on Windows the machine keeps the keys and sources it had before #1089 (#1089 criterion 2)', () => {
  const { read, asked } = windowsReaders()
  const machine = machineCapture({ platform: 'win32', read, k6Image: 'k6@sha256:x' })

  assert.equal(machine.cpu, 'ps:(Get-CimInstance Win32_Processor).Name')
  assert.equal(machine.logicalCores, 'ps:(Get-CimInstance Win32_Processor).NumberOfLogicalProcessors')
  assert.equal(machine.ramBytes, 'ps:(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory')
  assert.equal(machine.osBuild, 'ps:$o = Get-CimInstance Win32_OperatingSystem; "$($o.Caption) $($o.Version)"')
  assert.equal(machine.powerPlan, 'ps:powercfg /getactivescheme')
  assert.match(machine.powerLine, /PowerLineStatus$/)
  assert.equal(machine.dockerDesktop, 'docker version')
  assert.match(machine.wslConfig, /\.wslconfig/)
  assert.equal(machine.wslVersion, 'ps:wsl --version')
  assert.equal(machine.wsl2Vm, 'docker info')
  assert.equal(machine.dockerHost, undefined)
  assert.deepEqual(machine.unread, [])

  for (const key of ['capturedAt', 'cpu', 'logicalCores', 'ramBytes', 'osBuild', 'powerPlan', 'powerLine',
    'dockerDesktop', 'dockerEngine', 'wsl2Vm', 'wslConfig', 'wslVersion', 'node', 'k6', 'generators']) {
    assert.ok(key in machine, `Windows lost ${key}`)
  }

  assert.ok(!asked.some((question) => question.startsWith('/') || question === 'lscpu'), asked.join('\n'))
})

test('on Linux the Docker host is dockerHost, and there is no wsl2Vm (#1089 criterion 6)', () => {
  const { read } = linuxHost()
  const machine = machineCapture({ platform: 'linux', read })

  assert.equal(machine.dockerHost, 'docker info')
  assert.ok(!('wsl2Vm' in machine))
})

test('a mains supply that reads 0 is offline (#1089 criterion 1)', () => {
  const { read } = linuxHost({ files: { '/sys/class/power_supply/AC/online': '0\n' } })

  assert.equal(machineCapture({ platform: 'linux', read }).powerLine, 'AC offline')
})

test('a missing ps is written as read nothing, not thrown (#1089 criterion 5)', () => {
  const { read } = linuxHost({ commands: { 'ps -eo pid,comm,pcpu,cputime --sort=-pcpu': undefined } })

  assert.match(backgroundLoad({ platform: 'linux', read }), /ps: read nothing/)
})

test('a command that exits non-zero reads as nothing (#1089 criterion 5)', () => {
  const failing = liveReaders.command(process.execPath, ['-e', 'process.stdout.write("half"); process.exit(3)'])

  assert.equal(failing, undefined)
  assert.equal(liveReaders.command(process.execPath, ['-e', 'process.stdout.write("whole")']), 'whole')
})

test('a Docker reading that comes back empty is null and named in unread (#1089 criterion 3)', () => {
  const { read } = linuxHost()
  const machine = machineCapture({ platform: 'linux', read: { ...read, docker: () => undefined } })
  const kept = JSON.parse(JSON.stringify(machine))

  assert.equal(kept.dockerEngine, null)
  assert.equal(kept.dockerHost, null)
  assert.ok(machine.unread.includes('dockerEngine') && machine.unread.includes('dockerHost'), machine.unread.join(', '))
})

test('a missing docker is written as read nothing in the background load (#1089 criterion 5)', () => {
  const { read } = linuxHost()
  const text = backgroundLoad({ platform: 'linux', read: { ...read, docker: () => undefined } })

  assert.doesNotMatch(text, /undefined/)
  assert.match(text, /docker stats: read nothing/)
})

test('a PowerShell that reads nothing is written as read nothing in the background load (#1089 criterion 5)', () => {
  const read = { docker: () => 'kelir-backend-1\t1%\t100MiB', powershell: () => undefined }
  const text = backgroundLoad({ platform: 'win32', read })

  assert.doesNotMatch(text, /undefined/)
  assert.match(text, /Host: five seconds of CPU, then the busiest processes\nread nothing/)
})
