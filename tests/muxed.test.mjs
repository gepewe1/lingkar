import { test } from "node:test";
import assert from "node:assert/strict";
import {
  crc16Xmodem,
  muxedDepositAddress,
  decodeMuxedDepositAddress,
  decodeContractAddress,
  encodeContractAddress,
  isMuxedContractAddress,
} from "../frontend/muxed.js";

// Published test vector (CAP-84 / stellar-ios-mac-sdk docs): contract
// CA7Q...UWDA with muxed id 0 encodes to WA7Q...WWC.
const VECTOR_CONTRACT = "CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUWDA";
const VECTOR_W = "WA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUAAAAAAAAAAAAAWWC";

test("crc16-xmodem check value", () => {
  const bytes = new TextEncoder().encode("123456789");
  assert.equal(crc16Xmodem(bytes), 0x31c3);
});

test("matches the published CAP-84 muxed contract vector", () => {
  assert.equal(muxedDepositAddress(VECTOR_CONTRACT, 0), VECTOR_W);
  const decoded = decodeMuxedDepositAddress(VECTOR_W);
  assert.equal(decoded.contractAddress, VECTOR_CONTRACT);
  assert.equal(decoded.muxedId, 0n);
});

test("round-trips contract addresses and muxed ids incl. u64 max", () => {
  const idBytes = Uint8Array.from({ length: 32 }, (_, i) => (i * 7 + 3) & 0xff);
  const c = encodeContractAddress(idBytes);
  assert.equal(c.length, 56);
  assert.ok(c.startsWith("C"));
  assert.deepEqual(decodeContractAddress(c), idBytes);

  for (const muxedId of [0n, 1n, 1004n, 2n ** 63n, 2n ** 64n - 1n]) {
    const w = muxedDepositAddress(c, muxedId);
    assert.equal(w.length, 69);
    assert.ok(w.startsWith("W"));
    assert.ok(isMuxedContractAddress(w));
    const decoded = decodeMuxedDepositAddress(w);
    assert.equal(decoded.contractAddress, c);
    assert.equal(decoded.muxedId, muxedId);
  }
});

test("different seats get different deposit addresses for one contract", () => {
  const addrs = new Set(
    [0, 1, 2, 3, 4].map((seat) => muxedDepositAddress(VECTOR_CONTRACT, 1000 + seat)),
  );
  assert.equal(addrs.size, 5);
});

test("rejects corrupted, wrong-kind, and out-of-range input", () => {
  const w = muxedDepositAddress(VECTOR_CONTRACT, 42);
  const corrupted = w.slice(0, 10) + (w[10] === "A" ? "B" : "A") + w.slice(11);
  assert.equal(isMuxedContractAddress(corrupted), false);
  assert.equal(isMuxedContractAddress(VECTOR_CONTRACT), false); // C... is not W...
  assert.throws(() => decodeContractAddress(w)); // W... is not C...
  assert.throws(() => muxedDepositAddress(VECTOR_CONTRACT, 2n ** 64n));
  assert.throws(() => muxedDepositAddress(VECTOR_CONTRACT, -1));
  assert.throws(() => muxedDepositAddress("not-an-address", 1));
});
