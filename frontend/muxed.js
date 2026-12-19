// SEP-23 strkey helpers for muxed contract addresses (CAP-84, Protocol 30).
//
// A muxed contract address ("W...", 69 chars) is:
//   base32( version_byte 0xb0 (= 22 << 3)
//           || 32-byte contract id
//           || 8-byte big-endian u64 muxed id
//           || 2-byte CRC16-XMODEM checksum, little-endian )
// A plain contract address ("C...", 56 chars) is the same with version
// byte 0x10 (= 2 << 3) and no muxed id.
//
// No dependencies: works in the browser and in Node (>= 18) for tests.
// Cross-checked against the published CAP-84 / SDK test vector in
// tests/muxed.test.mjs. On 23 Dec, re-verify against @stellar/stellar-sdk
// >= 17.3.0 (first JS SDK that parses W... addresses) before testnet use.

const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const VERSION_CONTRACT = 2 << 3; // 0x10 -> 'C'
const VERSION_MUXED_CONTRACT = 22 << 3; // 0xb0 -> 'W'

export function crc16Xmodem(bytes) {
  let crc = 0x0000;
  for (const byte of bytes) {
    crc ^= byte << 8;
    for (let i = 0; i < 8; i++) {
      crc = crc & 0x8000 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
    }
  }
  return crc;
}

function base32Encode(bytes) {
  let bits = 0;
  let value = 0;
  let out = "";
  for (const byte of bytes) {
    value = (value << 8) | byte;
    bits += 8;
    while (bits >= 5) {
      out += ALPHABET[(value >>> (bits - 5)) & 31];
      bits -= 5;
    }
  }
  if (bits > 0) out += ALPHABET[(value << (5 - bits)) & 31];
  return out;
}

function base32Decode(str) {
  let bits = 0;
  let value = 0;
  const out = [];
  for (const ch of str) {
    const idx = ALPHABET.indexOf(ch);
    if (idx === -1) throw new Error(`invalid base32 character: ${ch}`);
    value = (value << 5) | idx;
    bits += 5;
    if (bits >= 8) {
      out.push((value >>> (bits - 8)) & 0xff);
      bits -= 8;
    }
  }
  return Uint8Array.from(out);
}

function encodeStrkey(versionByte, payload) {
  const body = Uint8Array.from([versionByte, ...payload]);
  const crc = crc16Xmodem(body);
  return base32Encode(Uint8Array.from([...body, crc & 0xff, (crc >> 8) & 0xff]));
}

function decodeStrkey(str, expectedVersion, expectedPayloadLength) {
  const raw = base32Decode(str);
  if (raw.length !== 1 + expectedPayloadLength + 2) {
    throw new Error(`unexpected strkey length ${raw.length}`);
  }
  if (raw[0] !== expectedVersion) {
    throw new Error(`unexpected version byte 0x${raw[0].toString(16)}`);
  }
  const body = raw.subarray(0, raw.length - 2);
  const crc = crc16Xmodem(body);
  if (raw[raw.length - 2] !== (crc & 0xff) || raw[raw.length - 1] !== ((crc >> 8) & 0xff)) {
    throw new Error("strkey checksum mismatch");
  }
  // Canonical form: re-encoding must reproduce the input exactly
  // (rejects non-zero padding bits in the final base32 character).
  if (encodeStrkey(expectedVersion, body.subarray(1)) !== str) {
    throw new Error("non-canonical strkey encoding");
  }
  return body.subarray(1);
}

/** Decode a C... contract address to its raw 32-byte contract id. */
export function decodeContractAddress(contractAddress) {
  return decodeStrkey(contractAddress, VERSION_CONTRACT, 32);
}

/** Encode raw 32-byte contract id as a C... address. */
export function encodeContractAddress(contractIdBytes) {
  if (contractIdBytes.length !== 32) throw new Error("contract id must be 32 bytes");
  return encodeStrkey(VERSION_CONTRACT, contractIdBytes);
}

/**
 * Derive a member's W... muxed contract deposit address from the Lingkar
 * contract's C... address and the member's muxed id (u64: number or BigInt).
 */
export function muxedDepositAddress(contractAddress, muxedId) {
  const contractId = decodeContractAddress(contractAddress);
  let id = BigInt(muxedId);
  if (id < 0n || id > 0xffffffffffffffffn) throw new Error("muxed id out of u64 range");
  const idBytes = new Uint8Array(8);
  for (let i = 7; i >= 0; i--) {
    idBytes[i] = Number(id & 0xffn);
    id >>= 8n;
  }
  return encodeStrkey(VERSION_MUXED_CONTRACT, Uint8Array.from([...contractId, ...idBytes]));
}

/** Decode a W... address back to { contractAddress, muxedId (BigInt) }. */
export function decodeMuxedDepositAddress(wAddress) {
  const payload = decodeStrkey(wAddress, VERSION_MUXED_CONTRACT, 40);
  const contractId = payload.subarray(0, 32);
  let muxedId = 0n;
  for (const byte of payload.subarray(32)) muxedId = (muxedId << 8n) | BigInt(byte);
  return { contractAddress: encodeContractAddress(contractId), muxedId };
}

export function isMuxedContractAddress(str) {
  try {
    decodeMuxedDepositAddress(str);
    return true;
  } catch {
    return false;
  }
}
