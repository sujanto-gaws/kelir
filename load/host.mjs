// The host a measurement runs on: the machine capture, its background load, and
// the user k6 writes the run's directory as. Out of `run.mjs` so the readings
// are tested without a stack: every reader is passed in.
//
// **Windows and Linux are read; any other host is said to be read for nothing**
// (#1089). A reading that comes back empty is `null` and named in `unread`, so
// an absent value never reads as a value nobody captured.

import { spawnSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'

/** Text, trimmed, or undefined when there is none. */
const text = (value) => value?.trim() || undefined

/** The live readers. Each returns its text, or undefined when nothing was read. */
export const liveReaders = {
  // `wsl.exe` writes UTF-16, which reads as text with a NUL in every other place.
  powershell: (command) =>
    text(
      spawnSync('powershell.exe', ['-NoProfile', '-Command', command], { encoding: 'utf8' }).stdout?.replace(/\0/g, ''),
    ),
  docker: (...args) => text(spawnSync('docker', args, { encoding: 'utf8' }).stdout),
  command: (command, args = []) => {
    const result = spawnSync(command, args, { encoding: 'utf8' })

    return result.status === 0 ? result.stdout : undefined
  },
  file: (path) => {
    try {
      return readFileSync(path, 'utf8')
    } catch {
      return undefined
    }
  },
  dir: (path) => {
    try {
      return readdirSync(path)
    } catch {
      return undefined
    }
  },
}

/** `Key: value` lines, as lscpu and /proc/meminfo write them. */
const field = (lines, key) =>
  lines
    ?.split('\n')
    .find((line) => line.startsWith(`${key}:`))
    ?.slice(key.length + 1)
    .trim() || undefined

/** The host, read on Windows. The keys the records before #1089 have. */
function windowsHost({ powershell, docker }) {
  return {
    readFrom: 'Windows: CIM, powercfg and wsl',
    cpu: powershell('(Get-CimInstance Win32_Processor).Name'),
    logicalCores: powershell('(Get-CimInstance Win32_Processor).NumberOfLogicalProcessors'),
    ramBytes: powershell('(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory'),
    osBuild: powershell('$o = Get-CimInstance Win32_OperatingSystem; "$($o.Caption) $($o.Version)"'),
    powerPlan: powershell('powercfg /getactivescheme'),
    powerLine: powershell(
      'Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SystemInformation]::PowerStatus.PowerLineStatus',
    ),
    dockerDesktop: docker('version', '--format', '{{.Server.Platform.Name}}'),
    wslConfig: powershell('Get-Content "$env:USERPROFILE\\.wslconfig" -ErrorAction SilentlyContinue'),
    wslVersion: powershell('wsl --version'),
  }
}

/** The host, read on Linux (#1089): what vmstat and top were read by hand for on 2026-12-08. */
function linuxHost({ command, file, dir }) {
  const lscpu = command('lscpu')
  const kib = Number(field(file('/proc/meminfo'), 'MemTotal')?.replace(/\s*kB$/, ''))
  const pretty = /^PRETTY_NAME="?([^"\n]*)"?$/m.exec(file('/etc/os-release') ?? '')?.[1]
  const kernel = text(file('/proc/sys/kernel/osrelease'))
  // A mains supply is a `Mains` type; its name is AC, ACAD or ADP1 by vendor.
  const mains = (dir('/sys/class/power_supply') ?? []).find((supply) => /^(AC|ADP)/.test(supply))
  const online = mains ? text(file(`/sys/class/power_supply/${mains}/online`)) : undefined

  return {
    readFrom: 'Linux: /proc, /sys, lscpu and /etc/os-release',
    cpu: field(lscpu, 'Model name'),
    logicalCores: field(lscpu, 'CPU(s)'),
    ramBytes: Number.isFinite(kib) && kib > 0 ? String(kib * 1024) : undefined,
    osBuild: pretty || kernel ? `${pretty ?? 'unknown distribution'}, kernel ${kernel ?? 'unknown'}` : undefined,
    loadAverage: text(file('/proc/loadavg'))?.split(/\s+/).slice(0, 3).join(' '),
    cpuGovernor: text(file('/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor')),
    powerLine: online === undefined ? undefined : `${mains} ${online === '1' ? 'online' : 'offline'}`,
  }
}

/** The host's own keys when it is neither: read for nothing, and said so. */
const unreadHost = (platform) => ({
  readFrom: `nothing: the host is ${platform}, and only Windows and Linux are read`,
  cpu: undefined,
  logicalCores: undefined,
  ramBytes: undefined,
  osBuild: undefined,
})

/** What the machine is, as `machine.json` keeps it (AC5). */
export function machineCapture({ platform = process.platform, read = liveReaders, k6Image } = {}) {
  const host = {
    ...(platform === 'win32' ? windowsHost(read) : platform === 'linux' ? linuxHost(read) : unreadHost(platform)),
    dockerEngine: read.docker('version', '--format', '{{.Server.Version}}'),
    // Named for Docker Desktop's VM on Windows; on Linux it is the host's own engine.
    [platform === 'win32' ? 'wsl2Vm' : 'dockerHost']: read.docker(
      'info',
      '--format',
      '{{.NCPU}} cpus, {{.MemTotal}} bytes, kernel {{.KernelVersion}}, {{.OperatingSystem}}',
    ),
  }
  const unread = Object.keys(host).filter((key) => host[key] === undefined)

  for (const key of unread) {
    host[key] = null
  }

  return {
    capturedAt: new Date().toISOString(),
    ...host,
    unread,
    node: process.version,
    k6: k6Image,
    generators:
      platform === 'win32'
        ? 'k6 in the Docker VM and Chromium on the host, both on this machine'
        : 'k6 in a container and Chromium on the host, both on this machine',
  }
}

/** Background load, in Docker and on the host, as the text a `background-*.tsv` keeps (AC5). */
export function backgroundLoad({ platform = process.platform, read = liveReaders } = {}) {
  const stats =
    read.docker('stats', '--no-stream', '--format', '{{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}') ??
    'docker stats: read nothing'

  if (platform === 'win32') {
    const host =
      read.powershell(
        `typeperf '\\Processor(_Total)\\% Processor Time' -sc 5 | Select-String '^"\\d';
       Get-Process | Sort-Object CPU -Descending | Select-Object -First 8 Name,
         @{n='cpuSeconds';e={[int]$_.CPU}} | Format-Table -AutoSize -HideTableHeaders`,
      ) ?? 'read nothing'

    return `${stats}\nHost: five seconds of CPU, then the busiest processes\n${host}`
  }

  if (platform === 'linux') {
    const vmstat = read.command('vmstat', ['1', '5']) ?? 'vmstat: read nothing\n'
    const busiest = read.command('ps', ['-eo', 'pid,comm,pcpu,cputime', '--sort=-pcpu'])
    const top = busiest ? busiest.split('\n').slice(0, 9).join('\n') : 'ps: read nothing'

    return `${stats}\nHost: vmstat 1 5, then the busiest processes\n${vmstat}${top}\n`
  }

  return `${stats}\nHost: read nothing: the host is ${platform}, and only Windows and Linux are read\n`
}

/**
 * The `docker run` arguments that make k6 write `/out` (#1086).
 *
 * The k6 image runs as uid 12345, and on a Linux host the run's directory is
 * the invoking user's, 775, so k6 could not open `k6-console.log`. Docker
 * Desktop's file sharing hides this on Windows and macOS, where it stays as it was.
 */
export function k6UserArgs({
  platform = process.platform,
  uid = process.getuid?.(),
  gid = process.getgid?.(),
} = {}) {
  return platform === 'linux' && uid !== undefined ? ['--user', `${uid}:${gid}`] : []
}
