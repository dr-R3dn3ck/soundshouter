import { describe, it, expect } from 'vitest'
import { encodeWav, peaks, nameFromFile } from '../src/js/wav.js'

// AudioBuffer stand-in: `channels` arrays of samples
function buffer(sampleRate, channels) {
  return {
    sampleRate,
    numberOfChannels: channels.length,
    length: channels[0].length,
    duration: channels[0].length / sampleRate,
    getChannelData: c => Float32Array.from(channels[c]),
  }
}

const header = wav => {
  const v = new DataView(wav.buffer)
  const str = (o, n) => String.fromCharCode(...wav.slice(o, o + n))
  return { riff: str(0, 4), wave: str(8, 4), format: v.getUint16(20, true), channels: v.getUint16(22, true),
    rate: v.getUint32(24, true), bits: v.getUint16(34, true), data: str(36, 4), dataBytes: v.getUint32(40, true),
    riffSize: v.getUint32(4, true), sample: i => v.getInt16(44 + i * 2, true) }
}

describe('WAV snippet encoding', () => {
  it('cuts exactly the chosen range (mono, 16 bit)', () => {
    const samples = Array.from({ length: 1000 }, (_, i) => (i % 100) / 100) // 1 s at 1 kHz
    const wav = encodeWav(buffer(1000, [samples]), 0.25, 0.75)
    const h = header(wav)
    expect([h.riff, h.wave, h.data]).toEqual(['RIFF', 'WAVE', 'data'])
    expect([h.format, h.channels, h.rate, h.bits]).toEqual([1, 1, 1000, 16])
    expect(h.dataBytes).toBe(500 * 2)           // only 0.5 s
    expect(wav.length).toBe(44 + 1000)
    expect(h.riffSize).toBe(36 + 1000)
    expect(h.sample(0)).toBe(Math.round(0.5 * 0x7fff - 0.5)) // sample 250 = 0.5
  })

  it('interleaves stereo and clamps values', () => {
    const wav = encodeWav(buffer(10, [[2, 0.5], [-2, -0.5]]), 0, 1)
    const h = header(wav)
    expect(h.channels).toBe(2)
    expect([h.sample(0), h.sample(1)]).toEqual([0x7fff, -0x8000])
    expect(h.sample(2)).toBe(Math.trunc(0.5 * 0x7fff))
  })

  it('keeps the range inside the buffer', () => {
    const wav = encodeWav(buffer(100, [new Array(100).fill(0)]), -1, 5)
    expect(header(wav).dataBytes).toBe(200)
    expect(header(encodeWav(buffer(100, [new Array(100).fill(0)]), 0.5, 0.5)).dataBytes).toBe(0)
  })

  it('computes peaks for the waveform', () => {
    const p = peaks(buffer(4, [[0, -1, 0.5, 0.25]]), 2)
    expect(p).toEqual([1, 0.5])
  })

  it('derives a name from the file name', () => {
    expect(nameFromFile('darth_vader_no.mp3')).toBe('darth vader no')
    expect(nameFromFile('a.b.wav')).toBe('a.b')
    expect(nameFromFile('x'.repeat(80) + '.wav')).toHaveLength(50)
  })
})
