import { spawn, execFileSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, openSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join, dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { SOUND_FILES, TOPIC, ADMIN_SECRET, silentWav } from './fixtures.js'

const here = dirname(fileURLToPath(import.meta.url))
const BIN = process.env.SOUNDSHOUTER_BIN ?? resolve(here, '../../soundshouter/target/debug/soundshouter')

function freePort() {
  return new Promise((res, rej) => {
    const s = createServer()
    s.unref()
    s.on('error', rej)
    s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => res(port)) })
  })
}

async function waitForHttp(url, proc, ms = 15000) {
  const end = Date.now() + ms
  while (Date.now() < end) {
    if (proc.exitCode !== null) throw new Error(`soundshouter exited with ${proc.exitCode}`)
    try { if ((await fetch(url)).ok) return } catch { /* not up yet */ }
    await new Promise(r => setTimeout(r, 100))
  }
  throw new Error(`server did not answer on ${url}`)
}

export default async function globalSetup() {
  if (!existsSync(BIN)) {
    throw new Error(`soundshouter binary not found at ${BIN}. Build it first (make e2e does: npm run build && cargo build).`)
  }

  const root = mkdtempSync(join(tmpdir(), 'soundshouter-e2e-'))
  const home = join(root, 'home')
  const configDir = join(home, '.config', 'soundshouter')
  const dataDir = join(home, '.local', 'share', 'soundshouter')
  mkdirSync(configDir, { recursive: true })
  mkdirSync(dataDir, { recursive: true })

  const [httpPort, mqttPort, consolePort] = [await freePort(), await freePort(), await freePort()]
  const db = join(dataDir, 'soundshouter.sqlite3')

  // Pre-written configs: init_app() only creates files that do not exist yet.
  writeFileSync(join(configDir, 'config.toml'), `[general]
sound_file_path = "${join(dataDir, 'sounds')}"
db_uri = "${db}"

[queue]
active = true
ip = "127.0.0.1"
port = ${mqttPort}
topic = "${TOPIC}"

[admin]
secret = "${ADMIN_SECRET}"

# the specs send many requests from one address; the limits have their own tests
[limits]
play_interval_ms = 0
upload_interval_secs = 0
admin_max_failures = 0

# party mode with the demo provider (no music service); the specs request from one address
[party]
enabled = true
provider = "demo"
max_open_per_nick = 2
request_interval_ms = 0
search_interval_ms = 0
`)
  writeFileSync(join(configDir, 'Rocket.toml'), `[default]
address = "127.0.0.1"
port = ${httpPort}
log_level = "critical"

[default.databases.soundshouter]
url = "${db}"
timeout = 10
`)
  writeFileSync(join(configDir, 'rumqttd.toml'), `id = 0
[router]
id = 0
max_connections = 100
max_outgoing_packet_count = 200
max_segment_size = 104857600
max_segment_count = 10

[v4.1]
name = "v4-1"
listen = "127.0.0.1:${mqttPort}"
next_connection_delay_ms = 1

[v4.1.connections]
connection_timeout_ms = 60000
max_payload_size = 20480
max_inflight_count = 100
dynamic_filters = true

[console]
listen = "127.0.0.1:${consolePort}"
`)

  const env = { ...process.env, HOME: home, XDG_CONFIG_HOME: join(home, '.config'), XDG_DATA_HOME: join(home, '.local', 'share') }
  delete env.ROCKET_CONFIG

  if (!process.env.E2E_AUDIO) {
    // No audio hardware needed: route ALSA's default device to the null plugin
    // (discards samples) and keep PipeWire/PulseAudio out of the way. The audio
    // player then runs its real code path, including opening the output stream.
    // E2E_AUDIO=1 uses the machine's real audio device instead.
    writeFileSync(join(home, '.asoundrc'), 'pcm.!default { type null }\nctl.!default { type hw card 0 }\n')
    const runtime = join(root, 'run')
    mkdirSync(runtime, { mode: 0o700 })
    Object.assign(env, { XDG_RUNTIME_DIR: runtime, PULSE_SERVER: 'none', PIPEWIRE_REMOTE: 'none' })
  }

  // Seed through the real CLI import.
  const src = join(root, 'import')
  for (const f of SOUND_FILES) {
    mkdirSync(dirname(join(src, f.path)), { recursive: true })
    writeFileSync(join(src, f.path), silentWav(f.seconds))
  }
  execFileSync(BIN, ['import', src], { env, stdio: 'ignore' })

  const log = openSync(join(root, 'serve.log'), 'a')
  const proc = spawn(BIN, ['serve'], { env, stdio: ['ignore', log, log], detached: true })
  const baseURL = `http://127.0.0.1:${httpPort}`
  await waitForHttp(`${baseURL}/api/v1/`, proc)

  process.env.E2E_BASE_URL = baseURL
  process.env.E2E_MQTT_URL = `mqtt://127.0.0.1:${mqttPort}`
  process.env.E2E_ROOT = root
  process.env.E2E_PID = String(proc.pid)
  proc.unref()
}
