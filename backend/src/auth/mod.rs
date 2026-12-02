//! Pure-Rust zero-dependency salted SHA-256 password hashing & RBAC permission catalog.

pub mod totp;

use rand::RngCore;

/// All granular RBAC permission codes mirrored 1:1 from BitBrowser's `menuList`.
pub const ALL_PERMISSIONS: &[&str] = &[
    "browser:list",
    "browser:open",
    "browser:create:single",
    "browser:update:single",
    "browser:delete:recycle",
    "browser:delete:forever",
    "browser:share",
    "browser:transform",
    "browser:clear:cache",
    "group:list",
    "group:add",
    "group:edit",
    "group:delete",
    "proxy:list",
    "proxy:add",
    "proxy:edit",
    "proxy:delete",
    "proxy:check",
    "recycle:list",
    "recycle:recover:selection",
    "recycle:recover:all",
    "recycle:delete:selection",
    "recycle:delete:all",
    "extensions:index",
    "extensions:manage",
    "logs:list",
    "setting:manage",
    "user:manage",
];

pub const LEADER_PERMISSIONS: &[&str] = &[
    "browser:list",
    "browser:open",
    "browser:create:single",
    "browser:update:single",
    "browser:delete:recycle",
    "browser:delete:forever",
    "browser:share",
    "browser:transform",
    "browser:clear:cache",
    "group:list",
    "group:add",
    "group:edit",
    "group:delete",
    "proxy:list",
    "proxy:add",
    "proxy:edit",
    "proxy:delete",
    "proxy:check",
    "recycle:list",
    "recycle:recover:selection",
    "recycle:recover:all",
    "recycle:delete:selection",
    "extensions:index",
    "extensions:manage",
    "logs:list",
    "setting:manage",
];

pub const MEMBER_PERMISSIONS: &[&str] = &[
    "browser:list",
    "browser:open",
    "browser:clear:cache",
    "group:list",
    "proxy:list",
    "proxy:check",
    "recycle:list",
    "extensions:index",
];

/// Generate a random 32-byte hex session token.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Hash password with random 16-byte salt using 20,000 iterated SHA-256 rounds.
/// Format: `sha256$<salt_hex>$<digest_hex>`
pub fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let salt_hex = hex::encode(salt);
    let digest = stretch_sha256(&salt, password.as_bytes());
    format!("sha256${}${}", salt_hex, hex::encode(digest))
}

/// Verify plaintext password against stored `sha256$<salt>$<digest>` hash (constant-time compare).
pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 3 || parts[0] != "sha256" {
        return false;
    }
    let Ok(salt) = hex::decode(parts[1]) else {
        return false;
    };
    let Ok(expected) = hex::decode(parts[2]) else {
        return false;
    };
    let actual = stretch_sha256(&salt, password.as_bytes());
    if actual.len() != expected.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (a, b) in actual.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn stretch_sha256(salt: &[u8], password: &[u8]) -> [u8; 32] {
    let mut initial = Vec::with_capacity(salt.len() + password.len());
    initial.extend_from_slice(salt);
    initial.extend_from_slice(password);
    let mut h = sha256(&initial);
    for _ in 0..19_999 {
        let mut buf = Vec::with_capacity(32 + salt.len());
        buf.extend_from_slice(&h);
        buf.extend_from_slice(salt);
        h = sha256(&buf);
    }
    h
}

/// Standard FIPS 180-4 SHA-256 implementation (zero external crate dependency).
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}
