//! Cryptographic Developer Attestation (RFC 8032 Ed25519) for Mihrab.
//!
//! Open-source safe design:
//! - ONLY the 32-byte Ed25519 PUBLIC KEY is compiled into the open-source core.
//! - The matching 32-byte private seed NEVER enters source control and NEVER leaves
//!   the developer's personal PC (sealed with Windows DPAPI + NTFS ACL + Guardian watchdog).
//! - Phone attestation uses a fresh 32-byte CSPRNG nonce + 45-second freshness window
//!   to prevent replay attacks, and verifies the Ed25519 signature inside Rust.
//! - Zero external crates: uses `sha2::Sha512` / `sha2::Sha256` already in `mihrab-core`.

use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha512};

/// Protocol domain separation tag (prevents cross-protocol signature reuse).
const ATTEST_DOMAIN: &str = "MIHRAB-DEV-ATTEST-V1";
const LEASE_DOMAIN: &str = "MIHRAB-DEV-LEASE-V1";

/// Maximum clock skew / network latency allowed for a live challenge-response (45 seconds).
const MAX_CHALLENGE_SKEW_MS: i64 = 45_000;

/// Public key of the legitimate Mihrab developer workstation (32 bytes = 64 hex chars).
/// Safe to publish in open source: cannot be used to forge signatures without the private key.
/// Populated when provisioning the local PC vault (`MihrabDevAuth`).
pub const EMBEDDED_DEV_PUBLIC_KEY_HEX: &str =
    "cfdfd00481205c30e238fcb4737273dd63c7ba3a69c8894a5001b8fd0546c4d2";

// =============================================================================
// Pure-Rust RFC 8032 Ed25519 (Curve25519 over GF(2^255 - 19))
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fe([u64; 5]); // 5 x 51-bit limbs representing elements mod p = 2^255 - 19

const MASK51: u64 = (1u64 << 51) - 1;

impl Fe {
    const ZERO: Fe = Fe([0, 0, 0, 0, 0]);
    const ONE: Fe = Fe([1, 0, 0, 0, 0]);

    /// Curve constant d = -121665 / 121666 mod p
    const D: Fe = Fe([
        0x00034dca135978a3,
        0x0001a8283b156ebd,
        0x0005e7a26001c029,
        0x000739c663a03cbb,
        0x00052036cee2b6ff,
    ]);

    /// 2 * d mod p
    const D2: Fe = Fe([
        0x00069b9426b2f159,
        0x00035050762add7a,
        0x0003cf44c0038052,
        0x0006738cc7407977,
        0x0002406d9dc56dff,
    ]);

    /// sqrt(-1) mod p = 2^((p-1)/4) mod p
    const SQRT_M1: Fe = Fe([
        0x00061b274a0ea0b0,
        0x0000d5a5fc8f189d,
        0x0007ef5e9cbd0c60,
        0x00078595a6804c9e,
        0x0002b8324804fc1d,
    ]);

    fn from_bytes(b: &[u8; 32]) -> Fe {
        let load = |off: usize| -> u64 {
            u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
        };
        let t0 = load(0);
        let t1 = load(6);
        let t2 = load(12);
        let t3 = load(19);
        let t4 = load(24);
        Fe([
            t0 & MASK51,
            (t1 >> 3) & MASK51,
            (t2 >> 6) & MASK51,
            (t3 >> 1) & MASK51,
            (t4 >> 12) & MASK51,
        ])
    }

    fn reduce(mut h: [u64; 5]) -> Fe {
        for _ in 0..2 {
            let c0 = h[0] >> 51;
            h[0] &= MASK51;
            h[1] += c0;
            let c1 = h[1] >> 51;
            h[1] &= MASK51;
            h[2] += c1;
            let c2 = h[2] >> 51;
            h[2] &= MASK51;
            h[3] += c2;
            let c3 = h[3] >> 51;
            h[3] &= MASK51;
            h[4] += c3;
            let c4 = h[4] >> 51;
            h[4] &= MASK51;
            h[0] += c4 * 19;
        }
        // Canonical reduction: subtract p if h >= p
        let mut q = (h[0] + 19) >> 51;
        q = (h[1] + q) >> 51;
        q = (h[2] + q) >> 51;
        q = (h[3] + q) >> 51;
        q = (h[4] + q) >> 51;
        h[0] += 19 * q;
        let c0 = h[0] >> 51;
        h[0] &= MASK51;
        h[1] += c0;
        let c1 = h[1] >> 51;
        h[1] &= MASK51;
        h[2] += c1;
        let c2 = h[2] >> 51;
        h[2] &= MASK51;
        h[3] += c2;
        let c3 = h[3] >> 51;
        h[3] &= MASK51;
        h[4] += c3;
        h[4] &= MASK51;
        Fe(h)
    }

    fn to_bytes(self) -> [u8; 32] {
        let Fe(h) = Fe::reduce(self.0);
        let mut out = [0u8; 32];
        let w0 = h[0] | (h[1] << 51);
        let w1 = (h[1] >> 13) | (h[2] << 38);
        let w2 = (h[2] >> 26) | (h[3] << 25);
        let w3 = (h[3] >> 39) | (h[4] << 12);
        out[0..8].copy_from_slice(&w0.to_le_bytes());
        out[8..16].copy_from_slice(&w1.to_le_bytes());
        out[16..24].copy_from_slice(&w2.to_le_bytes());
        out[24..32].copy_from_slice(&w3.to_le_bytes());
        out
    }

    fn add(self, o: Fe) -> Fe {
        Fe::reduce([
            self.0[0] + o.0[0],
            self.0[1] + o.0[1],
            self.0[2] + o.0[2],
            self.0[3] + o.0[3],
            self.0[4] + o.0[4],
        ])
    }

    fn sub(self, o: Fe) -> Fe {
        // Add 2*p to keep all limbs strictly positive before reducing
        const P0: u64 = 0x000fffffffffffda; // 2 * (2^51 - 19)
        const PN: u64 = 0x000ffffffffffffe; // 2 * (2^51 - 1)
        Fe::reduce([
            (self.0[0] + P0) - o.0[0],
            (self.0[1] + PN) - o.0[1],
            (self.0[2] + PN) - o.0[2],
            (self.0[3] + PN) - o.0[3],
            (self.0[4] + PN) - o.0[4],
        ])
    }

    fn neg(self) -> Fe {
        Fe::ZERO.sub(self)
    }

    fn mul(self, o: Fe) -> Fe {
        let a = self.0;
        let b = o.0;
        let a0 = a[0] as u128;
        let a1 = a[1] as u128;
        let a2 = a[2] as u128;
        let a3 = a[3] as u128;
        let a4 = a[4] as u128;
        let b0 = b[0] as u128;
        let b1 = b[1] as u128;
        let b2 = b[2] as u128;
        let b3 = b[3] as u128;
        let b4 = b[4] as u128;

        let b1_19 = b1 * 19;
        let b2_19 = b2 * 19;
        let b3_19 = b3 * 19;
        let b4_19 = b4 * 19;

        let mut t0 = a0 * b0 + a1 * b4_19 + a2 * b3_19 + a3 * b2_19 + a4 * b1_19;
        let mut t1 = a0 * b1 + a1 * b0 + a2 * b4_19 + a3 * b3_19 + a4 * b2_19;
        let mut t2 = a0 * b2 + a1 * b1 + a2 * b0 + a3 * b4_19 + a4 * b3_19;
        let mut t3 = a0 * b3 + a1 * b2 + a2 * b1 + a3 * b0 + a4 * b4_19;
        let mut t4 = a0 * b4 + a1 * b3 + a2 * b2 + a3 * b1 + a4 * b0;

        let c0 = t0 >> 51;
        t0 &= MASK51 as u128;
        t1 += c0;
        let c1 = t1 >> 51;
        t1 &= MASK51 as u128;
        t2 += c1;
        let c2 = t2 >> 51;
        t2 &= MASK51 as u128;
        t3 += c2;
        let c3 = t3 >> 51;
        t3 &= MASK51 as u128;
        t4 += c3;
        let c4 = t4 >> 51;
        t4 &= MASK51 as u128;
        t0 += c4 * 19;

        Fe::reduce([t0 as u64, t1 as u64, t2 as u64, t3 as u64, t4 as u64])
    }

    fn sq(self) -> Fe {
        self.mul(self)
    }

    fn pow2k(mut self, k: usize) -> Fe {
        for _ in 0..k {
            self = self.sq();
        }
        self
    }

    /// Computes self^(p-2) = self^-1 mod p
    fn invert(self) -> Fe {
        let t0 = self.sq();
        let t1 = t0.sq().sq();
        let t1 = self.mul(t1);
        let t0 = t0.mul(t1);
        let t2 = t0.sq();
        let t1 = t1.mul(t2);
        let t2 = t1.pow2k(5);
        let t1 = t2.mul(t1);
        let t2 = t1.pow2k(10);
        let t2 = t2.mul(t1);
        let t3 = t2.pow2k(20);
        let t2 = t3.mul(t2);
        let t2 = t2.pow2k(10);
        let t1 = t2.mul(t1);
        let t2 = t1.pow2k(50);
        let t2 = t2.mul(t1);
        let t3 = t2.pow2k(100);
        let t2 = t3.mul(t2);
        let t2 = t2.pow2k(50);
        let t1 = t2.mul(t1);
        let t1 = t1.pow2k(5);
        t1.mul(t0)
    }

    /// Computes self^((p-5)/8) = self^(2^252 - 3) mod p
    fn pow22523(self) -> Fe {
        let t0 = self.sq();
        let t1 = t0.sq().sq();
        let t1 = self.mul(t1);
        let t0 = t0.mul(t1);
        let t0 = t0.sq();
        let t0 = t1.mul(t0);
        let t1 = t0.pow2k(5);
        let t0 = t1.mul(t0);
        let t1 = t0.pow2k(10);
        let t1 = t1.mul(t0);
        let t2 = t1.pow2k(20);
        let t1 = t2.mul(t1);
        let t1 = t1.pow2k(10);
        let t0 = t1.mul(t0);
        let t1 = t0.pow2k(50);
        let t1 = t1.mul(t0);
        let t2 = t1.pow2k(100);
        let t1 = t2.mul(t1);
        let t1 = t1.pow2k(50);
        let t0 = t1.mul(t0);
        let t0 = t0.pow2k(2);
        t0.mul(self)
    }

    fn is_negative(self) -> bool {
        (self.to_bytes()[0] & 1) == 1
    }

    fn is_zero(self) -> bool {
        self.to_bytes() == [0u8; 32]
    }
}

/// Extended twisted Edwards point (X : Y : Z : T)
#[derive(Clone, Copy)]
struct Point {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

impl Point {
    const IDENTITY: Point = Point {
        x: Fe::ZERO,
        y: Fe::ONE,
        z: Fe::ONE,
        t: Fe::ZERO,
    };

    /// RFC 8032 standard base point B
    fn basepoint() -> Point {
        // y = 4/5 mod p, x = positive root
        let y = Fe([4, 0, 0, 0, 0]).mul(Fe([5, 0, 0, 0, 0]).invert());
        let mut b_bytes = y.to_bytes();
        b_bytes[31] &= 0x7f; // positive x
        Point::decompress(&b_bytes).expect("valid RFC 8032 basepoint")
    }

    fn add(self, o: Point) -> Point {
        let a = self.y.sub(self.x).mul(o.y.sub(o.x));
        let b = self.y.add(self.x).mul(o.y.add(o.x));
        let c = self.t.mul(Fe::D2).mul(o.t);
        let d = self.z.add(self.z).mul(o.z);
        let e = b.sub(a);
        let f = d.sub(c);
        let g = d.add(c);
        let h = b.add(a);
        Point {
            x: e.mul(f),
            y: g.mul(h),
            z: f.mul(g),
            t: e.mul(h),
        }
    }

    fn double(self) -> Point {
        let a = self.x.sq();
        let b = self.y.sq();
        let c = self.z.sq();
        let c = c.add(c);
        let h = a.add(b);
        let e = h.sub(self.x.add(self.y).sq());
        let g = a.sub(b);
        let f = c.add(g);
        Point {
            x: e.mul(f),
            y: g.mul(h),
            z: f.mul(g),
            t: e.mul(h),
        }
    }

    /// Scalar multiplication by a 32-byte little-endian scalar
    fn mul_scalar(self, scalar: &[u8; 32]) -> Point {
        let mut acc = Point::IDENTITY;
        let mut base = self;
        for &byte in scalar {
            for bit in 0..8 {
                if ((byte >> bit) & 1) == 1 {
                    acc = acc.add(base);
                }
                base = base.double();
            }
        }
        acc
    }

    fn compress(self) -> [u8; 32] {
        let zi = self.z.invert();
        let x = self.x.mul(zi);
        let y = self.y.mul(zi);
        let mut s = y.to_bytes();
        if x.is_negative() {
            s[31] |= 0x80;
        }
        s
    }

    fn decompress(bytes: &[u8; 32]) -> Option<Point> {
        let sign = (bytes[31] >> 7) == 1;
        let mut y_bytes = *bytes;
        y_bytes[31] &= 0x7f;
        let y = Fe::from_bytes(&y_bytes);
        // Reject non-canonical y >= p
        if y.to_bytes() != y_bytes {
            return None;
        }
        let y2 = y.sq();
        let u = y2.sub(Fe::ONE);
        let v = y2.mul(Fe::D).add(Fe::ONE);
        let v3 = v.sq().mul(v);
        let v7 = v3.sq().mul(v);
        let mut x = u.mul(v3).mul(u.mul(v7).pow22523());
        let check = v.mul(x.sq());
        if check.sub(u).is_zero() {
            // ok
        } else if check.add(u).is_zero() {
            x = x.mul(Fe::SQRT_M1);
        } else {
            return None;
        }
        if x.is_zero() && sign {
            return None;
        }
        if x.is_negative() != sign {
            x = x.neg();
        }
        Some(Point {
            x,
            y,
            z: Fe::ONE,
            t: x.mul(y),
        })
    }
}

/// Group order L = 2^252 + 27742317777372353535851937790883648493 (little-endian bytes)
const L_BYTES: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58,
    0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];

/// Checks strictly canonical scalar s < L
fn scalar_is_canonical(s: &[u8; 32]) -> bool {
    for i in (0..32).rev() {
        if s[i] < L_BYTES[i] {
            return true;
        }
        if s[i] > L_BYTES[i] {
            return false;
        }
    }
    false
}

/// Reduces an arbitrary little-endian byte slice modulo L (simple, exact bit-wise reduction).
fn reduce_mod_l(input: &[u8]) -> [u8; 32] {
    let mut rem = [0u8; 33]; // 1 extra byte for carry during shift-add
    for &byte in input.iter().rev() {
        for bit in (0..8).rev() {
            // rem = rem * 2 + bit
            let mut carry = (byte >> bit) & 1;
            for b in rem.iter_mut() {
                let next = (*b as u16) * 2 + (carry as u16);
                *b = (next & 0xff) as u8;
                carry = (next >> 8) as u8;
            }
            // if rem >= L, rem -= L
            if ge_l(&rem) {
                sub_l(&mut rem);
            }
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&rem[0..32]);
    out
}

fn ge_l(a: &[u8; 33]) -> bool {
    if a[32] > 0 {
        return true;
    }
    for i in (0..32).rev() {
        if a[i] > L_BYTES[i] {
            return true;
        }
        if a[i] < L_BYTES[i] {
            return false;
        }
    }
    true
}

fn sub_l(a: &mut [u8; 33]) {
    let mut borrow: i16 = 0;
    for i in 0..32 {
        let diff = (a[i] as i16) - (L_BYTES[i] as i16) - borrow;
        if diff < 0 {
            a[i] = (diff + 256) as u8;
            borrow = 1;
        } else {
            a[i] = diff as u8;
            borrow = 0;
        }
    }
    a[32] = ((a[32] as i16) - borrow) as u8;
}

/// Computes (a * b + c) mod L
fn scalar_mul_add(a: &[u8; 32], b: &[u8; 32], c: &[u8; 32]) -> [u8; 32] {
    let mut prod = [0u8; 64];
    for i in 0..32 {
        let mut carry: u32 = 0;
        for j in 0..32 {
            let v = (prod[i + j] as u32) + (a[i] as u32) * (b[j] as u32) + carry;
            prod[i + j] = (v & 0xff) as u8;
            carry = v >> 8;
        }
        prod[i + 32] = prod[i + 32].wrapping_add(carry as u8);
    }
    let mut carry: u16 = 0;
    for i in 0..32 {
        let v = (prod[i] as u16) + (c[i] as u16) + carry;
        prod[i] = (v & 0xff) as u8;
        carry = v >> 8;
    }
    for item in prod.iter_mut().skip(32) {
        if carry == 0 {
            break;
        }
        let v = (*item as u16) + carry;
        *item = (v & 0xff) as u8;
        carry = v >> 8;
    }
    reduce_mod_l(&prod)
}

fn clamp_scalar(mut s: [u8; 32]) -> [u8; 32] {
    s[0] &= 248;
    s[31] &= 127;
    s[31] |= 64;
    s
}

/// Derives the 32-byte RFC 8032 Ed25519 public key from a 32-byte private seed.
pub fn ed25519_public_key(seed: &[u8; 32]) -> [u8; 32] {
    let h = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&h[0..32]);
    let a = clamp_scalar(a);
    Point::basepoint().mul_scalar(&a).compress()
}

/// Signs `message` with a 32-byte private seed according to RFC 8032 Ed25519.
pub fn ed25519_sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let h = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&h[0..32]);
    let a = clamp_scalar(a);
    let prefix = &h[32..64];

    let pk = Point::basepoint().mul_scalar(&a).compress();

    let mut r_hash = Sha512::new();
    r_hash.update(prefix);
    r_hash.update(message);
    let r = reduce_mod_l(&r_hash.finalize());

    let cap_r = Point::basepoint().mul_scalar(&r).compress();

    let mut k_hash = Sha512::new();
    k_hash.update(cap_r);
    k_hash.update(pk);
    k_hash.update(message);
    let k = reduce_mod_l(&k_hash.finalize());

    let s = scalar_mul_add(&k, &a, &r);
    let mut sig = [0u8; 64];
    sig[0..32].copy_from_slice(&cap_r);
    sig[32..64].copy_from_slice(&s);
    sig
}

/// Verifies an RFC 8032 Ed25519 signature against a 32-byte public key.
pub fn ed25519_verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let Some(cap_a) = Point::decompress(public_key) else {
        return false;
    };
    let mut r_bytes = [0u8; 32];
    let mut s_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&signature[0..32]);
    s_bytes.copy_from_slice(&signature[32..64]);

    if !scalar_is_canonical(&s_bytes) {
        return false;
    }
    let Some(cap_r) = Point::decompress(&r_bytes) else {
        return false;
    };

    let mut k_hash = Sha512::new();
    k_hash.update(r_bytes);
    k_hash.update(public_key);
    k_hash.update(message);
    let k = reduce_mod_l(&k_hash.finalize());

    // Check [s]B == R + [k]A
    let lhs = Point::basepoint().mul_scalar(&s_bytes);
    let rhs = cap_r.add(cap_a.mul_scalar(&k));
    lhs.compress() == rhs.compress()
}

// =============================================================================
// Hex / Fingerprint / Protocol Transcript Helpers
// =============================================================================

pub fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

pub fn from_hex<const N: usize>(hex: &str) -> Result<[u8; N], String> {
    let clean = hex.trim();
    if clean.len() != N * 2 {
        return Err(format!("expected {} hex chars, got {}", N * 2, clean.len()));
    }
    let mut out = [0u8; N];
    for i in 0..N {
        out[i] = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16)
            .map_err(|_| "invalid hex character".to_string())?;
    }
    Ok(out)
}

pub fn public_key_fingerprint(pk: &[u8; 32]) -> String {
    let digest = Sha256::digest(pk);
    to_hex(&digest[0..16]) // 128-bit fingerprint (32 hex chars)
}

fn embedded_public_key() -> Result<[u8; 32], String> {
    let pk = from_hex::<32>(EMBEDDED_DEV_PUBLIC_KEY_HEX)?;
    if pk == [0u8; 32] {
        return Err("Developer public key is not provisioned".to_string());
    }
    Ok(pk)
}

fn attest_transcript(nonce_hex: &str, timestamp_ms: i64, device_id: &str, pk_hex: &str) -> Vec<u8> {
    format!("{ATTEST_DOMAIN}\n{}\n{timestamp_ms}\n{}\n{}", nonce_hex.trim().to_lowercase(), device_id.trim(), pk_hex.trim().to_lowercase())
        .into_bytes()
}

fn lease_transcript(device_id: &str, issued_ms: i64, expires_ms: i64, pk_hex: &str) -> Vec<u8> {
    format!("{LEASE_DOMAIN}\n{}\n{issued_ms}\n{expires_ms}\n{}", device_id.trim(), pk_hex.trim().to_lowercase())
        .into_bytes()
}

// =============================================================================
// Public Core API Dispatch (`dev_auth_*`)
// =============================================================================

pub fn action(name: &str, v: &Value) -> Result<Value, String> {
    match name {
        "dev_auth_info" => {
            let provisioned = embedded_public_key().is_ok();
            let fp = embedded_public_key()
                .map(|pk| public_key_fingerprint(&pk))
                .unwrap_or_default();
            Ok(json!({
                "protocolVersion": 1,
                "provisioned": provisioned,
                "publicKeyHex": EMBEDDED_DEV_PUBLIC_KEY_HEX,
                "fingerprint": fp,
            }))
        }
        "dev_auth_verify" => {
            let pk = match embedded_public_key() {
                Ok(k) => k,
                Err(e) => return Ok(json!({"verified": false, "reason": e})),
            };
            let nonce_hex = v["nonceHex"].as_str().unwrap_or_default().trim();
            if from_hex::<32>(nonce_hex).is_err() {
                return Ok(json!({"verified": false, "reason": "invalid_nonce"}));
            }
            let timestamp_ms = v["timestampMs"].as_i64().unwrap_or(0);
            let now_ms = v["nowMs"].as_i64().unwrap_or(0);
            if (now_ms - timestamp_ms).abs() > MAX_CHALLENGE_SKEW_MS {
                return Ok(json!({"verified": false, "reason": "challenge_expired"}));
            }
            let device_id = v["deviceId"].as_str().unwrap_or_default().trim();
            if device_id.is_empty() {
                return Ok(json!({"verified": false, "reason": "missing_device_id"}));
            }
            let expected_fp = public_key_fingerprint(&pk);
            if let Some(fp) = v["keyFingerprint"].as_str() {
                if !fp.eq_ignore_ascii_case(&expected_fp) {
                    return Ok(json!({"verified": false, "reason": "fingerprint_mismatch"}));
                }
            }
            let sig_hex = v["signatureHex"].as_str().unwrap_or_default();
            let Ok(sig) = from_hex::<64>(sig_hex) else {
                return Ok(json!({"verified": false, "reason": "invalid_signature_format"}));
            };
            let msg = attest_transcript(nonce_hex, timestamp_ms, device_id, EMBEDDED_DEV_PUBLIC_KEY_HEX);
            let ok = ed25519_verify(&pk, &msg, &sig);
            Ok(json!({
                "verified": ok,
                "reason": if ok { "ok" } else { "signature_invalid" },
                "fingerprint": expected_fp,
            }))
        }
        "dev_auth_verify_lease" => {
            let pk = match embedded_public_key() {
                Ok(k) => k,
                Err(e) => return Ok(json!({"verified": false, "reason": e})),
            };
            let device_id = v["deviceId"].as_str().unwrap_or_default().trim();
            let issued_ms = v["issuedMs"].as_i64().unwrap_or(0);
            let expires_ms = v["expiresMs"].as_i64().unwrap_or(0);
            let now_ms = v["nowMs"].as_i64().unwrap_or(0);
            if device_id.is_empty() || expires_ms <= issued_ms || now_ms > expires_ms {
                return Ok(json!({"verified": false, "reason": "lease_expired"}));
            }
            let sig_hex = v["signatureHex"].as_str().unwrap_or_default();
            let Ok(sig) = from_hex::<64>(sig_hex) else {
                return Ok(json!({"verified": false, "reason": "invalid_signature_format"}));
            };
            let msg = lease_transcript(device_id, issued_ms, expires_ms, EMBEDDED_DEV_PUBLIC_KEY_HEX);
            let ok = ed25519_verify(&pk, &msg, &sig);
            Ok(json!({"verified": ok, "reason": if ok { "ok" } else { "signature_invalid" }}))
        }
        "dev_auth_sign_challenge" => {
            // Local workstation signing helper: verifies derived pubkey matches embedded pubkey
            // (unless `allowAnyKey: true` is passed during initial vault provisioning).
            let seed = from_hex::<32>(v["seedHex"].as_str().unwrap_or_default())?;
            let derived_pk = ed25519_public_key(&seed);
            let derived_hex = to_hex(&derived_pk);
            if v["allowAnyKey"].as_bool() != Some(true) {
                let embedded = embedded_public_key()?;
                if derived_pk != embedded {
                    return Err("Local private key does not match embedded developer public key".to_string());
                }
            }
            let nonce_hex = v["nonceHex"].as_str().unwrap_or_default().trim();
            let _ = from_hex::<32>(nonce_hex)?;
            let timestamp_ms = v["timestampMs"].as_i64().ok_or("Missing timestampMs")?;
            let device_id = v["deviceId"].as_str().unwrap_or_default().trim();
            if device_id.is_empty() {
                return Err("Missing deviceId".to_string());
            }
            let msg = attest_transcript(nonce_hex, timestamp_ms, device_id, &derived_hex);
            let sig = ed25519_sign(&seed, &msg);

            // Optional signed lease for verified session persistence
            let lease_ttl_ms = v["leaseTtlMs"].as_i64().unwrap_or(12 * 3600 * 1000);
            let expires_ms = timestamp_ms + lease_ttl_ms;
            let lease_msg = lease_transcript(device_id, timestamp_ms, expires_ms, &derived_hex);
            let lease_sig = ed25519_sign(&seed, &lease_msg);

            Ok(json!({
                "signatureHex": to_hex(&sig),
                "publicKeyHex": derived_hex,
                "keyFingerprint": public_key_fingerprint(&derived_pk),
                "timestampMs": timestamp_ms,
                "lease": {
                    "deviceId": device_id,
                    "issuedMs": timestamp_ms,
                    "expiresMs": expires_ms,
                    "signatureHex": to_hex(&lease_sig),
                }
            }))
        }
        "dev_auth_derive_public" => {
            let seed = from_hex::<32>(v["seedHex"].as_str().unwrap_or_default())?;
            let pk = ed25519_public_key(&seed);
            Ok(json!({
                "publicKeyHex": to_hex(&pk),
                "fingerprint": public_key_fingerprint(&pk),
            }))
        }
        _ => Err(format!("Unknown dev_auth action: {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Official RFC 8032 Section 7.1 Test Vectors 1, 2, and 3!
    #[test]
    fn rfc8032_official_test_vectors() {
        // Vector 1 (empty message)
        let seed1 = from_hex::<32>(
            "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
        )
        .unwrap();
        let pk1_expected = from_hex::<32>(
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
        )
        .unwrap();
        let sig1_expected = from_hex::<64>(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        .unwrap();
        assert_eq!(ed25519_public_key(&seed1), pk1_expected);
        let sig1 = ed25519_sign(&seed1, b"");
        assert_eq!(sig1, sig1_expected);
        assert!(ed25519_verify(&pk1_expected, b"", &sig1));
        assert!(!ed25519_verify(&pk1_expected, b"x", &sig1));

        // Vector 2 (1-byte message 0x72)
        let seed2 = from_hex::<32>(
            "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
        )
        .unwrap();
        let pk2_expected = from_hex::<32>(
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        )
        .unwrap();
        let sig2_expected = from_hex::<64>(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        .unwrap();
        assert_eq!(ed25519_public_key(&seed2), pk2_expected);
        let sig2 = ed25519_sign(&seed2, &[0x72]);
        assert_eq!(sig2, sig2_expected);
        assert!(ed25519_verify(&pk2_expected, &[0x72], &sig2));

        // Vector 3 (2-byte message 0xaf82)
        let seed3 = from_hex::<32>(
            "c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7",
        )
        .unwrap();
        let pk3_expected = from_hex::<32>(
            "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
        )
        .unwrap();
        let sig3_expected = from_hex::<64>(
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac\
             18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        )
        .unwrap();
        assert_eq!(ed25519_public_key(&seed3), pk3_expected);
        let sig3 = ed25519_sign(&seed3, &[0xaf, 0x82]);
        assert_eq!(sig3, sig3_expected);
        assert!(ed25519_verify(&pk3_expected, &[0xaf, 0x82], &sig3));

        // Tampered signature must fail
        let mut bad = sig3;
        bad[0] ^= 1;
        assert!(!ed25519_verify(&pk3_expected, &[0xaf, 0x82], &bad));
    }
}
