// Leaderboard: loading the board and reporting finished game runs.
import { ref } from 'vue'
import axios from './axios'
import { nick, nickHeaders } from './nick.js'

/** bumped whenever the board may have changed (own result, live shout events) */
export const boardVersion = ref(0)
export function boardChanged() { boardVersion.value++ }

export async function fetchBoard(limit = 20) {
  const { data } = await axios.get(`/api/v1/leaderboard?limit=${limit}&me=${encodeURIComponent(nick.value)}`)
  return data
}

export function submitRun(game, points, seconds) {
  return axios.post(`/api/v1/leaderboard/${game}`,
    { points: Math.max(0, Math.floor(points)), seconds: Math.max(1, Math.round(seconds)) },
    { headers: nickHeaders() })
}

/**
 * Collects the points of one run and reports it when the run ends (or the game is
 * closed). Points from the autopilot do not count. `end(points)` uses the given
 * points (Kellerkind knows its run score) or the collected ones (Treffpunkt).
 */
export function createRunTracker(game, { now = () => Date.now(), submit = submitRun } = {}) {
  let start = now(), points = 0
  return {
    add(detail) { if (detail && !detail.auto && detail.points > 0) points += detail.points },
    get points() { return points },
    async end(explicit) {
      const p = explicit > 0 ? explicit : points
      const seconds = (now() - start) / 1000
      start = now(); points = 0
      if (p <= 0) return null
      try {
        const { data } = await submit(game, p, seconds)
        boardChanged()
        return data
      } catch {
        return null // implausible / too fast / offline: the run is just not counted
      }
    },
  }
}
