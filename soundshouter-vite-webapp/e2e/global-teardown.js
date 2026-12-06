import { rmSync } from 'node:fs'

export default async function globalTeardown() {
  const pid = Number(process.env.E2E_PID)
  if (pid) {
    try { process.kill(-pid, 'SIGTERM') } catch { /* already gone */ }
  }
  if (process.env.E2E_ROOT && !process.env.E2E_KEEP) {
    // set E2E_KEEP=1 to inspect serve.log and the database afterwards
    rmSync(process.env.E2E_ROOT, { recursive: true, force: true })
  }
}
