//! Salted SHA-256 password hashing & RBAC permission catalog.

pub mod totp;

use rand::RngCore;
use sha2::{Digest, Sha256};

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
    let mut digest = Sha256::new().chain_update(salt).chain_update(password).finalize();
    for _ in 0..19_999 {
        digest = Sha256::new().chain_update(digest).chain_update(salt).finalize();
    }
    digest.into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn existing_password_hashes_remain_valid() {
        let stored = "sha256$00112233445566778899aabbccddeeff$03de33346d7c1471db1df73f52f539b2a81a0a8e9f590c49580a7d4cd773de3f";
        assert!(super::verify_password("历史账号-兼容测试", stored));
        assert!(!super::verify_password("different", stored));
    }
}
