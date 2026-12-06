// Cuts a part out of decoded audio and encodes it as WAV (PCM 16 bit), so only the
// chosen snippet is uploaded.

/**
 * @param {{sampleRate:number, numberOfChannels:number, length:number, getChannelData:(c:number)=>Float32Array}} buffer
 *        an AudioBuffer (or anything shaped like one)
 * @param {number} start seconds
 * @param {number} end seconds
 * @returns {Uint8Array} the WAV file
 */
export function encodeWav(buffer, start, end) {
  const rate = buffer.sampleRate
  const channels = Math.min(buffer.numberOfChannels, 2)
  const from = Math.max(0, Math.floor(start * rate))
  const to = Math.min(buffer.length, Math.max(from, Math.round(end * rate)))
  const frames = to - from
  const dataBytes = frames * channels * 2

  const out = new Uint8Array(44 + dataBytes)
  const view = new DataView(out.buffer)
  const text = (offset, s) => { for (let i = 0; i < s.length; i++) out[offset + i] = s.charCodeAt(i) }
  text(0, 'RIFF')
  view.setUint32(4, 36 + dataBytes, true)
  text(8, 'WAVEfmt ')
  view.setUint32(16, 16, true)             // fmt chunk size
  view.setUint16(20, 1, true)              // PCM
  view.setUint16(22, channels, true)
  view.setUint32(24, rate, true)
  view.setUint32(28, rate * channels * 2, true)
  view.setUint16(32, channels * 2, true)
  view.setUint16(34, 16, true)
  text(36, 'data')
  view.setUint32(40, dataBytes, true)

  const data = []
  for (let c = 0; c < channels; c++) data.push(buffer.getChannelData(c))
  let offset = 44
  for (let i = from; i < to; i++) {
    for (let c = 0; c < channels; c++) {
      const s = Math.max(-1, Math.min(1, data[c][i]))
      view.setInt16(offset, s < 0 ? s * 0x8000 : s * 0x7fff, true)
      offset += 2
    }
  }
  return out
}

/** Peaks (0..1) for drawing a waveform with `width` columns. */
export function peaks(buffer, width) {
  const data = buffer.getChannelData(0)
  const per = Math.max(1, Math.floor(data.length / width))
  const out = new Array(width).fill(0)
  for (let x = 0; x < width; x++) {
    let max = 0
    const startIdx = x * per
    for (let i = startIdx; i < Math.min(data.length, startIdx + per); i++) {
      const v = Math.abs(data[i])
      if (v > max) max = v
    }
    out[x] = max
  }
  return out
}

/** File name without extension, trimmed to the 50 characters the server accepts. */
export function nameFromFile(fileName) {
  return String(fileName).replace(/\.[^.]+$/, '').replace(/[_]+/g, ' ').trim().slice(0, 50)
}
