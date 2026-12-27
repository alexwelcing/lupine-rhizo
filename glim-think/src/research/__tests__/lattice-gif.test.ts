import { expect, it } from "vitest";
import { renderLatticeGif } from "../lattice-gif";

// Independently read LZW code lengths so broken dictionaries, width transitions
// or truncated frames fail even if their GIF header and trailer are intact.
function pixelCount(data: Uint8Array, min: number) {
  const clear = 1 << min;
  const lengths = new Uint16Array(4096).fill(1, 0, clear);
  let bits = min + 1, next = clear + 2, previous = 0, count = 0;
  for (let pos = 0; pos + bits <= data.length * 8;) {
    const i = pos >> 3;
    const word = data[i] | data[i + 1] << 8 | data[i + 2] << 16;
    const code = (word >>> (pos & 7)) & ((1 << bits) - 1);
    pos += bits;
    if (code === clear) {
      bits = min + 1;
      next = clear + 2;
      previous = 0;
      continue;
    }
    if (code === clear + 1) return count;
    if (code > next || (!previous && code >= clear)) throw new Error("Undefined LZW code");
    if (previous && next < 4096) {
      lengths[next++] = previous + 1;
      if (next === 1 << bits && bits < 12) bits++;
    }
    previous = lengths[code];
    count += previous;
  }
  throw new Error("Missing LZW end code");
}

it("writes 60 complete frames in an infinitely repeating six-second GIF", () => {
  const file = renderLatticeGif();
  expect(file.length).toBeLessThan(2 * 1024 * 1024);
  const word = (i: number) => file[i] + file[i + 1] * 256;
  const text = (i: number, n: number) => new TextDecoder().decode(file.subarray(i, i + n));
  expect([text(0, 6), word(6), word(8)]).toEqual(["GIF89a", 384, 216]);
  let i = 13 + 3 * (2 << (file[10] & 7));
  expect(text(i + 3, 11)).toBe("NETSCAPE2.0");
  expect(word(i + 16)).toBe(0);
  i += 19;
  const sizes = new Set<number>();
  const data = new Uint8Array(384 * 216 * 2);
  for (let frame = 0; frame < 60; frame++) {
    expect([file[i], file[i + 1], word(i + 4)]).toEqual([0x21, 0xf9, 10]);
    i += 8;
    expect([file[i], word(i + 5), word(i + 7)]).toEqual([0x2c, 384, 216]);
    const min = file[i + 10];
    i += 11;
    let length = 0;
    while (file[i]) {
      const size = file[i++];
      data.set(file.subarray(i, i + size), length);
      length += size;
      i += size;
    }
    i++;
    sizes.add(length);
    expect(pixelCount(data.subarray(0, length), min)).toBe(384 * 216);
  }
  expect(sizes.size).toBeGreaterThan(30);
  expect(file[i]).toBe(0x3b);
  expect(i + 1).toBe(file.length);
});

it("reproduces the same day and varies the next day", () => {
  const file = renderLatticeGif(20261227);
  const matches = (other: Uint8Array) => other.length === file.length && other.every((v, i) => v === file[i]);
  expect(matches(renderLatticeGif(20261227))).toBe(true);
  expect(matches(renderLatticeGif(20261228))).toBe(false);
});
