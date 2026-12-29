//! Verifies hashes imported from Jellyfin (`$PBKDF2-SHA512$iterations=N$SALT$HASH`, hex).
//! After a successful login the password is re-hashed with Laravel's hasher; `hash` keeps a Jellyfin one beside it for the way back.

use std::num::NonZeroU32;

use laravel::model::update;

use larafin_db::User;

use crate::token_cache::forget;

/// A hash imported from Jellyfin is checked once, then replaced by a Laravel hash.
pub(crate) async fn upgrade_imported(user: &mut User, password: &str) -> laravel::Result<bool> {
    if !user.password.as_str().starts_with("$PBKDF2") {
        return Ok(false);
    }
    let (stored, given) = (user.password.as_str().to_owned(), password.to_owned());
    // 210000 rounds of PBKDF2 would stall the async runtime.
    if !laravel::task::spawn_blocking(move || verify(&stored, &given)).await? {
        return Ok(false);
    }
    update!(user { password: password }).await?;
    forget().await?;
    Ok(true)
}

/// Keeps a Jellyfin hash of a password just set or checked, so the account can go back to Jellyfin.
pub async fn keep(user: &mut User, password: &str) -> laravel::Result<()> {
    let password = password.to_owned();
    let hashed = laravel::task::spawn_blocking(move || hash(&password)).await?;
    update!(user { jellyfin_password: Some(hashed) }).await?;
    forget().await?;
    Ok(())
}

/// Jellyfin's `CryptographyProvider.CreatePasswordHash`: PBKDF2-SHA512, 210000 iterations, a 16-byte salt, upper-case hex.
fn hash(password: &str) -> String {
    const ITERATIONS: u32 = 210_000;
    let mut salt = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut salt).expect("the system has randomness");
    let mut out = [0u8; 64];
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA512, NonZeroU32::new(ITERATIONS).expect("non-zero"), &salt, password.as_bytes(), &mut out);
    format!("$PBKDF2-SHA512$iterations={ITERATIONS}${}${}", hex::encode_upper(salt), hex::encode_upper(out))
}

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
        let made = super::hash("secret");
        assert!(made.starts_with("$PBKDF2-SHA512$iterations=210000$") && super::verify(&made, "secret") && !super::verify(&made, "wrong"));
    }
}
