// Round trips through the exported ABI, plus the Chromium 86 feature gate.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

const WASM = fileURLToPath(new URL("../dist/compress.wasm", import.meta.url));
const module = new WebAssembly.Module(readFileSync(WASM));
const api = new WebAssembly.Instance(module).exports;

const OP = { deflate: 0, inflate: 1, lz4Encode: 2, lz4Decode: 3, lzmaEncode: 4, lzmaDecode: 5, lzwEncode: 6, lzwDecode: 7 };

// Input and extra bytes (dictionary / format) share one buffer; `process` splits at input.length.
function run(op, input, extra = [], level = 0, strategy = 0) {
  const ptr = api.prepare(input.length + extra.length);
  const memory = new Uint8Array(api.memory.buffer);
  memory.set(input, ptr);
  memory.set(extra, ptr + input.length);
  const status = api.process(op, input.length, level, strategy);
  const out = new Uint8Array(api.memory.buffer, api.output_ptr(), api.output_len()).slice();
  return { status, out, consumed: api.consumed() };
}
const ok = (...args) => {
  const r = run(...args);
  assert.equal(r.status, 0, new TextDecoder().decode(r.out));
  return r;
};

const text = new TextEncoder().encode("the quick brown fox jumps over the lazy dog ".repeat(200));
const noise = Uint8Array.from({ length: 5000 }, (_, i) => (i * 2654435761) >>> 24);
const samples = { empty: new Uint8Array(0), text, noise };

test("module has no imports and exposes the ABI", () => {
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  const names = WebAssembly.Module.exports(module).map((e) => e.name);
  for (const name of ["memory", "prepare", "process", "output_ptr", "output_len", "consumed"]) assert.ok(names.includes(name), name);
});

test("only Chromium 86 wasm features", (t) => {
  const probe = spawnSync("wasm-tools", ["--version"]);
  if (probe.error) return t.skip("wasm-tools not installed");
  const features = ["-all", "mvp", "sign-extension", "saturating-float-to-int", "bulk-memory", "mutable-global", "multi-value", "floats"];
  const r = spawnSync("wasm-tools", ["validate", `--features=${features.join(",")}`, WASM], { encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
});

for (const [name, data] of Object.entries(samples)) {
  test(`deflate ${name}: interoperates with node zlib`, () => {
    for (const strategy of [0, 1, 2, 3, 4]) {
      const packed = ok(OP.deflate, data, [], 6, strategy).out;
      assert.deepEqual(new Uint8Array(zlib.inflateRawSync(packed)), data);
    }
    const ours = new Uint8Array(zlib.deflateRawSync(data));
    const r = ok(OP.inflate, ours);
    assert.deepEqual(r.out, data);
    assert.equal(r.consumed, ours.length);
  });

  test(`lz4 ${name}: round trip`, () => {
    const packed = ok(OP.lz4Encode, data, [], 1).out;
    assert.deepEqual(ok(OP.lz4Decode, packed, [], 1 << 20).out, data);
  });

  test(`lzma ${name}: round trip`, () => {
    const packed = ok(OP.lzmaEncode, data, [], 5, 1 << 16).out;
    assert.deepEqual(ok(OP.lzmaDecode, packed).out, data);
  });

  test(`lzw ${name}: round trip`, () => {
    for (const flags of [0, 1, 3, 5, 7]) {
      const extra = [8, 12, flags, 0];
      const packed = ok(OP.lzwEncode, data, extra).out;
      assert.deepEqual(ok(OP.lzwDecode, packed, extra).out, data, `flags ${flags}`);
    }
  });
}

test("deflate dictionary", () => {
  const dict = text.slice(0, 1000);
  const packed = ok(OP.deflate, text.slice(0, 500), dict, 9).out;
  assert.deepEqual(new Uint8Array(zlib.inflateRawSync(packed, { dictionary: dict })), text.slice(0, 500));
  assert.deepEqual(ok(OP.inflate, packed, dict).out, text.slice(0, 500));
});

test("inflate reports consumed bytes before trailing data", () => {
  const packed = new Uint8Array(zlib.deflateRawSync(text));
  const r = ok(OP.inflate, Uint8Array.from([...packed, 1, 2, 3]));
  assert.equal(r.consumed, packed.length);
  assert.deepEqual(r.out, text);
});

const message = (r) => (assert.equal(r.status, -1), new TextDecoder().decode(r.out));

test("errors return -1 with a specific message", () => {
  assert.match(message(run(99, text)), /unknown compression operation/);
  assert.match(message(run(OP.deflate, text, [], 10)), /DEFLATE level/);
  assert.match(message(run(OP.deflate, text, [], 6, 9)), /strategy/);
  assert.match(message(run(OP.lzmaEncode, text, [], 10, 1 << 16)), /LZMA level/);
  assert.match(message(run(OP.lzmaEncode, text, [], 5, 100)), /dictionary size/);
  assert.equal(run(OP.inflate, text.slice(0, 10)).status, -1);
  assert.equal(run(OP.lzwEncode, text, [9, 12, 0, 0]).status, -1);
  assert.equal(run(OP.lzmaDecode, noise.slice(0, 20)).status, -1);
});

test("input_len beyond the buffer is an error, not a trap", () => {
  api.prepare(4);
  assert.equal(api.process(OP.lz4Encode, 100, 1, 0), -1);
});

test("decoders honour set_limit", () => {
  const big = new Uint8Array(100000).fill(97);
  const deflated = ok(OP.deflate, big, [], 6).out;
  const lzma = ok(OP.lzmaEncode, big, [], 5, 1 << 16).out;
  const lz4 = ok(OP.lz4Encode, big, [], 1).out;
  const lzwExtra = [8, 12, 3, 0];
  const lzw = ok(OP.lzwEncode, big, lzwExtra).out;
  api.set_limit(1000);
  try {
    assert.match(message(run(OP.inflate, deflated)), /limit/);
    assert.match(message(run(OP.lzmaDecode, lzma)), /limit/);
    assert.equal(run(OP.lz4Decode, lz4, [], 1 << 20).status, -1);
    assert.match(message(run(OP.lzwDecode, lzw, lzwExtra)), /limit/);
  } finally {
    api.set_limit(1 << 28);
  }
  assert.deepEqual(ok(OP.inflate, deflated).out, big);
});

test("lzma header cannot demand more dictionary memory than the limit", () => {
  // props 0x5d, 2 GiB dictionary, unknown size, no payload.
  const header = [0x5d, 0, 0, 0, 0x80, ...Array(8).fill(0xff), 0, 0, 0, 0, 0];
  api.set_limit(1 << 20);
  try {
    assert.equal(run(OP.lzmaDecode, Uint8Array.from(header)).status, -1);
  } finally {
    api.set_limit(1 << 28);
  }
});

test("lzw round trips across widths, alphabets and flags when an end code is present", () => {
  let seed = 1;
  const rnd = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
  for (const bits of [1, 2, 4, 8]) {
    const data = Uint8Array.from({ length: 1500 }, () => Math.floor(rnd() ** 3 * (1 << bits)));
    for (const maxWidth of [bits + 2, 9, 12, 16]) {
      for (let flags = 2; flags < 64; flags++) {
        if (!(flags & 2)) continue;
        for (const alphabetBits of [0, 2, 5]) {
          const alphabet = Array.from({ length: alphabetBits ? 1 << alphabetBits : 0 }, (_, i) => 65 + i);
          const extra = [bits, maxWidth, flags, 0x3d, ...alphabet];
          const label = `bits ${bits} width ${maxWidth} flags ${flags} alphabet ${alphabetBits}`;
          const packed = ok(OP.lzwEncode, data, extra).out;
          assert.deepEqual(ok(OP.lzwDecode, packed, extra).out, data, label);
        }
      }
    }
  }
});
