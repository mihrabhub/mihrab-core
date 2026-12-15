//! Local device-to-device sync contract, pairing validation, and conflict resolution.

pub const SYNC_PROTOCOL_VERSION: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncSourcePreference {
    LatestWins,
    PreferLocal,
    PreferRemote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRecord<T> {
    pub updated_at_ms: u64,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDecision {
    KeepLocal,
    ApplyRemote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingOffer {
    pub protocol_version: u32,
    pub code: String,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingError {
    ProtocolMismatch { expected: u32, actual: u32 },
    Expired,
    InvalidCode,
}

/// Constant-time-style byte comparison to avoid timing leaks on pairing codes.
fn eq_constant_time(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn validate_pairing(
    offer: &PairingOffer,
    entered_code: &str,
    now_ms: u64,
) -> Result<(), PairingError> {
    if offer.protocol_version != SYNC_PROTOCOL_VERSION {
        return Err(PairingError::ProtocolMismatch {
            expected: SYNC_PROTOCOL_VERSION,
            actual: offer.protocol_version,
        });
    }
    if now_ms >= offer.expires_at_ms {
        return Err(PairingError::Expired);
    }
    if !eq_constant_time(offer.code.trim().as_bytes(), entered_code.trim().as_bytes()) {
        return Err(PairingError::InvalidCode);
    }
    Ok(())
}

pub fn resolve_conflict<T>(
    local: &SyncRecord<T>,
    remote: &SyncRecord<T>,
    preference: SyncSourcePreference,
) -> SyncDecision {
    match preference {
        SyncSourcePreference::PreferLocal => SyncDecision::KeepLocal,
        SyncSourcePreference::PreferRemote => SyncDecision::ApplyRemote,
        SyncSourcePreference::LatestWins => {
            if remote.updated_at_ms > local.updated_at_ms {
                SyncDecision::ApplyRemote
            } else {
                SyncDecision::KeepLocal
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pairing_protocol_expiry_and_code() {
        let offer = PairingOffer {
            protocol_version: SYNC_PROTOCOL_VERSION,
            code: "482910".into(),
            expires_at_ms: 5000,
        };
        assert!(validate_pairing(&offer, "482910", 1000).is_ok());
        assert_eq!(
            validate_pairing(&offer, "000000", 1000),
            Err(PairingError::InvalidCode)
        );
        assert_eq!(
            validate_pairing(&offer, "482910", 6000),
            Err(PairingError::Expired)
        );
    }

    #[test]
    fn latest_wins_and_first_sync_source_override() {
        let local = SyncRecord {
            updated_at_ms: 1000,
            value: "wird-a",
        };
        let remote = SyncRecord {
            updated_at_ms: 2000,
            value: "wird-b",
        };
        assert_eq!(
            resolve_conflict(&local, &remote, SyncSourcePreference::LatestWins),
            SyncDecision::ApplyRemote
        );
        assert_eq!(
            resolve_conflict(&local, &remote, SyncSourcePreference::PreferLocal),
            SyncDecision::KeepLocal
        );
    }
}
