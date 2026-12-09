// What `two-backends.mjs` reads out of a log, and that its steps pass the refusals.

import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import {
  answersOf,
  benchesOf,
  bootstrapOf,
  countOf,
  failoverFailures,
  isEven,
  keptLogName,
  lastClaimAt,
  levelCount,
  lockWaitMs,
  mailOnceFailures,
  mailOnceRecord,
  oneBackendWhile,
  pollGapMs,
  raceSummary,
  recreateDatabase,
  restartFailures,
  restartGap,
  splitFailures,
  startPair,
} from './two-backends.mjs'

test('each bootstrap line reads as its own outcome, and "created" is not the deferred one', () => {
  const says = (message) => bootstrapOf(`INFO bootstrap: ${message}`)

  assert.equal(says('created the first administrator; it must change its password'), 'created')
  assert.equal(says('another instance created the first administrator; standing down'), 'deferred at the re-read')
  assert.equal(says('another instance is creating the first administrator; standing down'), 'deferred at the lock')
  assert.equal(bootstrapOf('INFO listening'), 'found a user')
})

test('the lock wait is read from the migrator\'s own statement, and absent is not zero', () => {
  const log = 'x\nTRACE sqlx::query: summary="SELECT pg_advisory_lock($1)" elapsed=2.4s elapsed_secs=2.2834\ny'

  assert.equal(lockWaitMs(log), 2283)
  assert.equal(lockWaitMs('no such line'), null)
})

test('a level is read from its field and not from the words of a line', () => {
  const log = [
    '2026-11-02T12:46:07Z  WARN sqlx::query: slow',
    '2026-11-02T12:46:07Z  INFO kelir: the word ERROR in a message',
    '2026-11-02T12:46:07Z ERROR kelir: a failure',
  ].join('\n')

  assert.equal(levelCount(log, 'ERROR'), 1)
  assert.equal(levelCount(log, 'WARN'), 1)
  assert.equal(countOf('AS tenant_deleted, AS tenant_deleted', 'AS tenant_deleted'), 2)
})

test('every `two` step passes the refusals before it touches anything', () => {
  const refused = (environment) =>
    spawnSync(process.execPath, ['run.mjs', 'two', 'up'], {
      env: { ...process.env, ...environment },
      encoding: 'utf8',
    })

  for (const environment of [
    { KELIR_LOAD_PROJECT: 'kelir-staging' },
    { KELIR_LOAD_PORT: '8090' },
    { KELIR_LOAD_DATABASE: 'kelir_dev' },
  ]) {
    const { status, stderr } = refused(environment)

    assert.equal(status, 2, stderr)
    assert.match(stderr, /refused/)
  }
})

// The split itself is CI's `Caddy spreads two backends`; this names its cause.
test('the shipped Caddyfile has one upstream, a dynamic one in round robin (#854)', () => {
  const shipped = readFileSync(new URL('../deploy/staging/Caddyfile', import.meta.url), 'utf8')

  assert.equal(countOf(shipped, 'reverse_proxy'), countOf(shipped, 'reverse_proxy {'))
  assert.equal(countOf(shipped, 'reverse_proxy {'), 1)
  assert.match(shipped, /^\t\t\tdynamic a \{\r?\n\t\t\t\tname backend\r?\n\t\t\t\tport 8080\r?$/m)
  assert.match(shipped, /^\t\t\tlb_policy round_robin\r?$/m)
  assert.doesNotMatch(shipped, /reverse_proxy backend:8080/)
})

// #854's readings through the shipped Caddyfile, and what round robin should read.
const reading = ([a, b]) => ({ sent: a + b, counted: [a, b], statuses: { 200: a + b } })
const run = (serial, concurrent, rest = {}) => ({
  inUse: true,
  serial: reading(serial),
  concurrent: reading(concurrent),
  smokeExit: 0,
  ...rest,
})

test('even is within 5 % of half, and every reading #854 took on the shipped file is not', () => {
  assert.equal(isEven(reading([150, 150])), true)
  assert.equal(isEven(reading([135, 165])), true)
  assert.equal(isEven(reading([165, 135])), true)
  assert.equal(isEven(reading([134, 166])), false)
  assert.equal(isEven(reading([0, 0])), false)

  for (const shipped of [[0, 300], [300, 0], [93, 207], [118, 182], [201, 99]]) {
    assert.equal(isEven(reading(shipped)), false, `[${shipped}]`)
  }
})

test('the even run fails on either reading, and passes only when both are even', () => {
  assert.deepEqual(splitFailures('even', run([150, 150], [149, 151])), [])
  assert.match(splitFailures('even', run([0, 300], [150, 150])).join('\n'), /^serial: \[0,300\] of 300 is not even/)
  assert.match(splitFailures('even', run([150, 150], [118, 182])).join('\n'), /^ten at a time: \[118,182\]/)
})

test('the control holds only when serial traffic stayed on one instance', () => {
  assert.deepEqual(splitFailures('one-sided', run([0, 300], [118, 182])), [])
  assert.deepEqual(splitFailures('one-sided', run([300, 0], [150, 150])), [])
  assert.match(splitFailures('one-sided', run([150, 150], [150, 150])).join('\n'), /reached both/)
})

test('a split is not read from a count that does not add up, a failed smoke or another file', () => {
  const short = { sent: 300, counted: [150, 149] }

  assert.match(splitFailures('even', { ...run([150, 150], [150, 150]), serial: short }).join('\n'), /counted 299 of 300/)
  assert.match(splitFailures('even', run([150, 150], [150, 150], { smokeExit: 1 })).join('\n'), /smoke exited 1/)
  assert.match(splitFailures('one-sided', run([0, 300], [0, 300], { inUse: false })).join('\n'), /not serving/)

  const failed = { ...reading([150, 150]), statuses: { 200: 299, 502: 1 } }

  assert.match(splitFailures('even', { ...run([150, 150], [150, 150]), concurrent: failed }).join('\n'), /not all 200/)
})

// #854's failover and restart, judged from their records.
const probe = (start, status) => ({ start, end: start + 100, status })
const answers = Array.from({ length: 300 }, (_, index) => probe(index * 40, 200))
const failoverRun = (rest = {}) => ({
  inUse: true,
  answers: answersOf(answers, 3_000, 9_000),
  benches: benchesOf([{ start: 3_100, status: [{ address: '10.89.0.3:8080', fails: 1 }] }]),
  marks: { stop: 3_000, stopped: 4_000, start: 9_000, ready: 12_000, rejoined: 24_000 },
  served: { beforeStop: [40, 40], all: [200, 100] },
  ...rest,
})

test('a failover passes on 200s alone, a counted refusal and a rejoin in time, and fails without each', () => {
  assert.deepEqual(failoverRun().answers.whileOneServed, 150)
  assert.deepEqual(failoverRun().benches, { '10.89.0.3:8080': { maxFails: 1, from: 3_100, until: 3_100 } })
  assert.deepEqual(failoverFailures(failoverRun()), [])

  const fails = (rest, reason) => assert.match(failoverFailures(failoverRun(rest)).join('\n'), reason)

  fails({ answers: answersOf([...answers, probe(5_000, 502)], 3_000, 9_000) }, /1 of 301 answered other than 200/)
  fails({ answers: answersOf([...answers, probe(5_000, 0)], 3_000, 9_000) }, /\{"0":1,"200":300\}/)
  fails({ answers: answersOf(answers, 20_000, 20_500) }, /while one backend was stopped/)
  fails({ answers: { ...failoverRun().answers, whileOneServed: 9 } }, /9 requests were sent while one backend was stopped, fewer than 10/)
  assert.deepEqual(failoverFailures(failoverRun({ answers: { ...failoverRun().answers, whileOneServed: 10 } })), [])
  fails({ benches: benchesOf([{ start: 0, status: [{ address: '10.89.0.3:8080', fails: 0 }] }, { start: 1, status: null }]) }, /never counted a failed dial/)
  fails({ marks: { stop: 3_000, start: 9_000, ready: 12_000 } }, /served nothing through Caddy within 14000 ms/)
  fails({ marks: { stop: 3_000, start: 9_000, ready: 12_000, rejoined: 26_001 } }, /within 14000 ms/)
  fails({ marks: { stop: 3_000, start: 9_000 } }, /never reported ready/)
  fails({ served: { beforeStop: [80, 0], all: [200, 100] } }, /had served nothing/)
  fails({ served: { beforeStop: [40, 40], all: [200, 99] } }, /counted 299 of the 300/)
  fails({ inUse: false }, /not serving/)
})

test('a restart gap runs from the backend\'s own readiness to Caddy\'s first 200 for good', () => {
  const inside = [probe(0, 200), probe(1_000, 0), probe(2_000, 0), probe(3_000, 200)]
  const gapOf = (...through) => restartGap({ through: [probe(0, 200), probe(1_500, 502), ...through], inside }, 500)

  // A 200 sent before the backend's last refusal, or followed by a 503, is not Caddy back.
  assert.deepEqual(gapOf(probe(1_900, 200), probe(3_200, 503), probe(33_000, 200)), {
    wentDown: true,
    readyAt: 3_100,
    caddyAt: 33_100,
    gapMs: 30_000,
  })
  assert.deepEqual(gapOf(probe(2_500, 200), probe(3_200, 200)).gapMs, 0)
  assert.deepEqual(gapOf(probe(3_200, 200)).gapMs, 200)
  assert.deepEqual(gapOf(probe(3_200, 503)).caddyAt, null)
  assert.deepEqual(restartGap({ through: [], inside: [probe(0, 200), probe(1_000, 200)] }, 500).wentDown, false)
  assert.deepEqual(restartGap({ through: [], inside: [probe(1_000, 0)] }, 500).readyAt, null)
})

test('a restart fails past 5 s, on a backend never down, and on more than one backend', () => {
  const gap = { wentDown: true, readyAt: 3_100, caddyAt: 8_100, gapMs: 5_000 }
  const fails = (rest) => restartFailures({ inUse: true, backends: 1, gap, ...rest }).join('\n')

  assert.equal(fails(), '')
  assert.match(fails({ gap: { ...gap, caddyAt: 8_101, gapMs: 5_001 } }), /5001 ms after the backend was ready/)
  assert.match(fails({ gap: { ...gap, caddyAt: null, gapMs: null } }), /never answered \/health\/ready 200/)
  assert.match(fails({ gap: { wentDown: false, readyAt: null, caddyAt: null, gapMs: null } }), /^the backend was never seen down/)
  assert.match(fails({ gap: { wentDown: true, readyAt: null, caddyAt: null, gapMs: null } }), /^the backend never reported ready/)
  assert.match(fails({ backends: 2 }), /2 backends were running/)
  assert.match(fails({ inUse: false }), /not serving/)
})

// The release run's findings on 2026-12-08 (#1087, #1088, #1090, #1091).

test('race provisions the serving role again on each database it makes (#1087)', () => {
  const calls = []

  recreateDatabase({ config: { database: 'kelir_load_ab12cd34' }, compose: (...args) => calls.push(args.join(' ')) })

  const created = calls.findIndex((call) => call.includes('CREATE DATABASE "kelir_load_ab12cd34"'))
  const provisioned = calls.findIndex((call) => call.includes('/docker-entrypoint-initdb.d/serving-role.sh'))

  assert.ok(created >= 0, calls.join('\n'))
  assert.ok(provisioned > created, `the serving role is not provisioned after CREATE DATABASE:\n${calls.join('\n')}`)
  assert.match(calls[provisioned], /POSTGRES_DB=kelir_load_ab12cd34/)
})

test('the serving-role script runs again on a cluster whose role already exists (#1087)', () => {
  const script = readFileSync(new URL('./seed/serving-role.sh', import.meta.url), 'utf8')

  // A role is the cluster's and outlives a dropped database: a bare CREATE ROLE
  // stops the second run under ON_ERROR_STOP before any grant is made.
  assert.doesNotMatch(script, /^CREATE ROLE/m)
  assert.match(script, /WHERE NOT EXISTS \(SELECT FROM pg_roles WHERE rolname = 'kelir_app'\)/)
  assert.match(script, /\\gexec/)
})

/** The sender's claim as the backend has it now, logged as sqlx logs it at trace. */
function claimLogged(at) {
  const source = readFileSync(new URL('../kelir-backend/src/modules/notification/repository.rs', import.meta.url), 'utf8')
  const body = source.slice(source.indexOf('pub async fn claim_deliveries'))
  const statement = body.slice(body.indexOf('r#"') + 3, body.indexOf('"#'))

  return `${at} ${at} TRACE sqlx::query: summary="WITH claimed AS ( …" db.statement=${JSON.stringify(`\n\n${statement}\n`)} rows_affected=0`
}

test('the mail-once check reads the claim the sender makes now (#1088)', () => {
  const log = [
    claimLogged('2026-12-08T10:00:00.250000000Z'),
    '2026-12-08T10:00:01.000000000Z 2026-12-08T10:00:01Z  INFO kelir: listening',
    claimLogged('2026-12-08T10:00:05.250000000Z'),
  ].join('\n')

  assert.equal(lastClaimAt(log), Date.parse('2026-12-08T10:00:05.250Z'))
  assert.equal(lastClaimAt('2026-12-08T10:00:01.000000000Z INFO kelir: listening'), null)
})

test('mail once fails on a second mail, and on a control that does not read 2 (#1088)', () => {
  const once = (count) => ({ notifications: count, mails: count })
  const result = (rest = {}) => ({
    startedTogether: once(64),
    heldOnTheRelay: once(3),
    afterOneRestarted: [once(4), once(4), once(4), once(4)],
    control: { notifications: 1, mailsBefore: 1, mails: 2 },
    ...rest,
  })

  assert.deepEqual(mailOnceFailures(result()), [])
  assert.match(mailOnceFailures(result({ heldOnTheRelay: { notifications: 3, mails: 4 } })).join('\n'), /held on the relay: 4 mails for 3 notifications/)
  assert.match(mailOnceFailures(result({ afterOneRestarted: [once(4), { notifications: 4, mails: 5 }] })).join('\n'), /round 2: 5 mails/)
  assert.match(mailOnceFailures(result({ control: { notifications: 1, mailsBefore: 1, mails: 1 } })).join('\n'), /put back to PENDING read 1 mails, not 2/)
  assert.match(mailOnceFailures(result({ control: undefined })).join('\n'), /no control/)
})

test('restart keeps instance 2\'s log, and leaves two backends even when it fails (#1090)', async () => {
  const steps = []
  const ops = {
    keepLog: (n) => steps.push(`keep log ${n}`),
    scale: (count) => steps.push(`scale ${count}`),
    bothListening: async () => steps.push('both listening'),
  }

  await oneBackendWhile(ops, async () => steps.push('restart'))
  assert.deepEqual(steps, ['keep log 2', 'scale 1', 'restart', 'scale 2', 'both listening'])

  steps.length = 0
  await assert.rejects(
    oneBackendWhile(ops, async () => {
      throw new Error('Caddy never answered')
    }),
    /Caddy never answered/,
  )
  assert.deepEqual(steps, ['keep log 2', 'scale 1', 'scale 2', 'both listening'])
})

test('race reads RestartCount once both are ready and settled, and keeps the ERROR lines (#1091)', async () => {
  const steps = []
  let exited = false
  const container = (n) => ({
    State: { StartedAt: `2026-12-08T10:00:0${n}.000000000Z` },
    RestartCount: n === 2 && exited ? 1 : 0,
  })
  const failure = '2026-12-08T10:00:03.000000000Z 2026-12-08T10:00:03Z ERROR kelir: migration failed'
  const io = {
    start: async () => steps.push('start'),
    inspect: () => (steps.push('inspect'), [container(1), container(2)]),
    // Instance 2 exits while the pair starts, and its policy starts it again.
    listening: async () => ((exited = true), steps.push('listening')),
    ready: async () => (steps.push('ready'), true),
    settle: async () => steps.push('settle'),
    logs: () => ['2026-12-08T10:00:04.000000000Z 2026-12-08T10:00:04Z  INFO kelir: listening', `${failure}\nlistening`],
  }
  const reading = await startPair({ psql: () => '1\n', config: { project: 'p' } }, 'empty', io)

  assert.deepEqual(reading.restarts, [0, 1])
  assert.ok(steps.lastIndexOf('inspect') > steps.indexOf('settle'), steps.join(', '))
  assert.ok(steps.indexOf('settle') > steps.indexOf('ready'), steps.join(', '))
  assert.equal(reading.ready, true)
  assert.deepEqual(reading.errors, [0, 1])
  assert.deepEqual(reading.errorLines, [[], [failure]])
  assert.equal(reading.startGapMs, 1_000)
})

// test-engineer's B20 campaign (plan 23 §4 gate 6): mutations the fix's own
// tests let through, each seen red against the mutation and green against the fix.

test('the serving role is made by the statement \\gexec runs, its password a literal (#1087 criterion 3)', () => {
  const script = readFileSync(new URL('./seed/serving-role.sh', import.meta.url), 'utf8')

  // `\gexec` in a comment, or `;` in its place, prints the CREATE ROLE and runs
  // nothing, so the first start makes no role; `%s` or `%I` breaks the password.
  assert.match(
    script,
    /^SELECT format\('CREATE ROLE kelir_app WITH LOGIN PASSWORD %L', :'app_password'\)\nWHERE NOT EXISTS \(SELECT FROM pg_roles WHERE rolname = 'kelir_app'\) \\gexec$/m,
  )
})

/** A statement of `notification/repository.rs`, logged as sqlx logs it at trace. */
function statementLogged(at, fn) {
  const source = readFileSync(new URL('../kelir-backend/src/modules/notification/repository.rs', import.meta.url), 'utf8')
  const body = source.slice(source.indexOf(`pub async fn ${fn}`))
  const statement = body.slice(body.indexOf('r#"') + 3, body.indexOf('"#'))

  return `${at} ${at} TRACE sqlx::query: db.statement=${JSON.stringify(`\n\n${statement}\n`)} rows_affected=1`
}

test('the claim is told from the sender\'s other statements on notifications (#1088 criterion 1)', () => {
  const log = [
    statementLogged('2026-12-08T10:00:00.250000000Z', 'claim_deliveries'),
    statementLogged('2026-12-08T10:00:00.900000000Z', 'mark_delivered'),
    statementLogged('2026-12-08T10:00:01.100000000Z', 'mark_all_read'),
    statementLogged('2026-12-08T10:00:01.200000000Z', 'mark_read'),
  ].join('\n')

  assert.equal(lastClaimAt(log), Date.parse('2026-12-08T10:00:00.250Z'))
})

test('mail once fails on fewer mails than notifications, in every measured group (#1088 criterion 4)', () => {
  const once = (count) => ({ notifications: count, mails: count })
  const result = (rest = {}) => ({
    startedTogether: once(64),
    heldOnTheRelay: once(3),
    afterOneRestarted: [once(4), once(4)],
    control: { notifications: 1, mailsBefore: 1, mails: 2 },
    ...rest,
  })

  assert.match(mailOnceFailures(result({ startedTogether: { notifications: 64, mails: 65 } })).join('\n'), /started together: 65 mails for 64 notifications/)
  assert.match(mailOnceFailures(result({ startedTogether: { notifications: 64, mails: 63 } })).join('\n'), /started together: 63 mails/)
  assert.match(mailOnceFailures(result({ afterOneRestarted: [once(4), { notifications: 4, mails: 0 }] })).join('\n'), /round 2: 0 mails/)
  assert.equal(mailOnceFailures(result({ heldOnTheRelay: { notifications: 3, mails: 2 } })).length, 1)
})

test('a control that reads other than 2 fails, 3 as much as 1 (#1088 criterion 5)', () => {
  const failures = mailOnceFailures({
    startedTogether: { notifications: 1, mails: 1 },
    heldOnTheRelay: { notifications: 1, mails: 1 },
    afterOneRestarted: [],
    control: { notifications: 1, mailsBefore: 1, mails: 3 },
  })

  assert.match(failures.join('\n'), /read 3 mails, not 2/)
})

test('restart returns the check\'s own result, and only after both listen (#1090 criteria 2, 3)', async () => {
  const steps = []
  let listen
  const ops = {
    keepLog: () => steps.push('keep log'),
    scale: (count) => steps.push(`scale ${count}`),
    bothListening: () => new Promise((done) => (listen = done)).then(() => steps.push('both listening')),
  }
  const restarted = oneBackendWhile(ops, async () => ({ pass: false, gapMs: 6_200 })).then((result) => {
    steps.push('returned')

    return result
  })

  await new Promise((done) => setImmediate(done))
  assert.ok(!steps.includes('returned'), `restart returned before both listened: ${steps.join(', ')}`)
  listen()
  assert.deepEqual(await restarted, { pass: false, gapMs: 6_200 })
  assert.deepEqual(steps.slice(-2), ['both listening', 'returned'])
})

/** A pair whose instance 2 exits as it starts and is started again: a new StartedAt, RestartCount 1. */
function crashingPair({ ready = true } = {}) {
  const steps = []
  let exited = false
  const container = (n) => ({
    State: { StartedAt: n === 2 && exited ? '2026-12-08T10:00:09.000000000Z' : `2026-12-08T10:00:0${n}.000000000Z` },
    RestartCount: n === 2 && exited ? 1 : 0,
  })
  const io = {
    start: async () => steps.push('start'),
    inspect: () => (steps.push('inspect'), [container(1), container(2)]),
    listening: async (_, since) => ((exited = true), steps.push(`listening since ${since}`)),
    ready: async () => (steps.push('ready'), ready),
    settle: async () => steps.push('settle'),
    logs: (_, since) => (steps.push(`logs since ${since}`), ['', '']),
  }

  return { steps, io }
}

const pairCtx = { psql: () => '1\n', config: { project: 'p' } }

test('race reads the logs only after ready and settle, from the first start (#1091 criteria 1, 5)', async () => {
  const { steps, io } = crashingPair()

  await startPair(pairCtx, 'empty', io)

  const logsAt = steps.findIndex((step) => step.startsWith('logs'))

  assert.ok(logsAt > steps.indexOf('settle') && steps.indexOf('settle') > steps.indexOf('ready'), steps.join(', '))
  assert.equal(steps[logsAt], 'logs since 2026-12-08T10:00:01.000000000Z')
  assert.ok(steps.includes('listening since 2026-12-08T10:00:01.000000000Z'), steps.join(', '))
})

test('a round whose pair is not ready says so (#1091 criterion 4)', async () => {
  const { io } = crashingPair({ ready: false })

  assert.equal((await startPair(pairCtx, 'empty', io)).ready, false)
})

test('startGapMs is the first StartedAt\'s, not the restarted one\'s (#1091 criterion 6)', async () => {
  const { io } = crashingPair()
  const reading = await startPair(pairCtx, 'empty', io)

  assert.deepEqual(reading.restarts, [0, 1])
  assert.equal(reading.startGapMs, 1_000)
})

test('the poll gap is read when both instances have claimed, and is null when either has not (#1088 criterion 6)', () => {
  const at = (time) => Date.parse(`2026-12-08T10:00:${time}Z`)

  assert.equal(pollGapMs([at('00.250'), at('01.450')]), 1_200)
  assert.equal(pollGapMs([at('04.900'), at('00.100')]), 200)
  assert.equal(pollGapMs([at('00.000'), at('05.000')]), 0)
  assert.equal(pollGapMs([null, at('01.450')]), null)
  assert.equal(pollGapMs([at('00.250'), null]), null)
  assert.equal(pollGapMs([null, null]), null)
})

test('mail once passes only when nothing fails, and keeps why (#1088 criterion 7)', () => {
  const once = (count) => ({ notifications: count, mails: count })
  const readings = (rest = {}) => ({
    startedTogether: once(64),
    heldOnTheRelay: once(3),
    afterOneRestarted: [once(4), once(4), once(4), once(4)],
    control: { notifications: 1, mailsBefore: 1, mails: 2 },
    ...rest,
  })
  const passing = mailOnceRecord(readings())

  assert.equal(passing.pass, true)
  assert.deepEqual(passing.failures, [])
  assert.deepEqual(passing.control, { notifications: 1, mailsBefore: 1, mails: 2 })

  for (const failing of [
    readings({ startedTogether: { notifications: 64, mails: 65 } }),
    readings({ afterOneRestarted: [once(4), { notifications: 4, mails: 3 }] }),
    readings({ control: { notifications: 1, mailsBefore: 1, mails: 1 } }),
    readings({ control: undefined }),
  ]) {
    const record = mailOnceRecord(failing)

    assert.equal(record.pass, false, JSON.stringify(failing))
    assert.deepEqual(record.failures, mailOnceFailures(failing))
    assert.ok(record.failures.length > 0 && record.failures.every((text) => typeof text === 'string'))
  }
})

test('restart keeps instance 2\'s log as backend-2-<ts>.log (#1090 criterion 1)', () => {
  assert.equal(keptLogName(2, 1_765_188_000_000), 'backend-2-1765188000000.log')
  assert.equal(keptLogName(1, 7), 'backend-1-7.log')
})

test('race\'s last line counts the rounds not ready, and totals restarts and ERROR lines per instance (#1091 criterion 4)', () => {
  const round = (ready, restarts, errors) => ({ ready, restarts, errors })

  assert.deepEqual(
    raceSummary([round(true, [0, 1], [0, 2]), round(false, [1, 0], [3, 0]), round(true, [0, 2], [0, 1]), round(false, [0, 0], [0, 0])]),
    { starts: 4, notReady: 2, restarts: [1, 3], errorLines: [3, 3] },
  )
  assert.deepEqual(raceSummary([round(true, [0, 0], [0, 0])]), { starts: 1, notReady: 0, restarts: [0, 0], errorLines: [0, 0] })
})
