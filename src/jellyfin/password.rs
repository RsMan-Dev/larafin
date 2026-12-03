//! Verifies hashes imported from Jellyfin (`$PBKDF2-SHA512$iterations=N$SALT$HASH`, hex).
//! After a successful login the password is re-hashed with Laravel's hasher.

use std::num::NonZeroU32;

pub fn verify(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$').skip(1);
    let (Some("PBKDF2-SHA512"), Some(params), Some(salt), Some(hash)) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let iterations = params.strip_prefix("iterations=").and_then(|n| n.parse().ok()).and_then(NonZeroU32::new);
    let (Some(iterations), Ok(salt), Ok(hash)) = (iterations, hex::decode(salt), hex::decode(hash)) else { return false };
    ring::pbkdf2::verify(ring::pbkdf2::PBKDF2_HMAC_SHA512, iterations, &salt, password.as_bytes(), &hash).is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn verifies_jellyfin_pbkdf2() {
        // Generated with Python: hashlib.pbkdf2_hmac("sha512", b"secret", bytes.fromhex("00112233"), 1000).hex()
        let stored = concat!("$PBKDF2-SHA512$iterations=1000$00112233$", "9135A7758F51B7D2A50E611FA4E898F83989FEC72F0870511EA08D43804FF6B784BFD54D55091DDAA605541A9295F0E32134A9C6FEF301E92547D6C3BDD65381");
        assert!(super::verify(stored, "secret"));
        assert!(!super::verify(stored, "wrong"));
        assert!(!super::verify("not a hash", "secret"));
    }
}
