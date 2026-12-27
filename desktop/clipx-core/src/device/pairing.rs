use crate::message::proto::DeviceType;
use sha2::{Digest, Sha256};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

/// Fixed 4xxx codes carried in PreTransportControl — the only vocabulary
/// either side needs to explain why a pair/connect attempt stopped.
pub mod control {
    pub const USER_DENIED: u32 = 4001;
    pub const CODE_MISMATCH: u32 = 4002;
    /// This control was changed from `SIGNATURE_INVALID` to `INVALID_SIGNATURE`
    /// The reason is to keep wording meaningful, this change won't break the protocol
    /// It is more of a code/wording-level change than a protocol level change, the protocol uses/sends
    /// a number(4003) it represents/hold which was never changed
    pub const INVALID_SIGNATURE: u32 = 4003;
    pub const TIMEOUT: u32 = 4004;
    pub const ALREADY_TRUSTED: u32 = 4005;
    pub const UNKNOWN_DEVICE: u32 = 4006;
    pub const PROTOCOL_ERROR: u32 = 4007;
    /// Sent by the responder side of a connect-challenge race to tell the
    /// losing initiator to stand down: a connect request for this device is
    /// already in flight on a different socket, so the caller should drop
    /// its own attempt instead of treating this as a hard failure.
    pub const CONNECT_IN_PROGRESS: u32 = 4008;
    pub const PROTOCOL_VERSION_COMPATIBILITY_ERROR: u32 = 4009;
    /// The revealed initiator nonce doesn't hash to the commit it sent
    /// earlier — either a bug, or a peer trying to change its nonce after
    /// learning ours. Treated the same as a bad signature: abort, don't trust.
    pub const COMMIT_MISMATCH: u32 = 4010;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairStage {
    Dialing,               // initiator only: Connect sent, waiting for the socket
    AwaitingPeerResponse,  // initiator: Request sent, waiting Response
    AwaitingLocalApproval, // responder: Request received, waiting user's allow/deny
    AwaitingChallenge,     // responder: Response sent, waiting Challenge (the commit)
    // --- commit-then-reveal: neither nonce is known to both sides until
    // after the initiator has locked in (committed to) its own ---
    AwaitingChallengeAck, // initiator: commit sent, waiting responder's nonce_r
    AwaitingReveal,       // responder: nonce_r sent, waiting initiator's nonce_i reveal
    AwaitingSignature,    // initiator: reveal sent, waiting ChallengeResponse
    AwaitingCodeConfirm,  // both: waiting local user to confirm the displayed code
    AwaitingAck,          // responder: signed + confirmed, waiting Ack
}

#[derive(Debug)]
pub struct PairSession {
    pub role: Role,
    pub stage: PairStage,
    pub started_at: Instant,
    pub _peer_addr: SocketAddr,
    pub peer_public_key: Option<[u8; 32]>,
    pub peer_name: Option<String>,
    pub peer_device_type: DeviceType,
    /// Initiator's nonce. On the initiator this is generated early, kept
    /// locally, and only sent (revealed) after the responder's nonce_r is
    /// in hand. On the responder this is only populated once the reveal
    /// arrives and its hash has been checked against `commit`.
    pub nonce_i: Option<[u8; 32]>,
    /// Responder's nonce, generated fresh per session and sent in the
    /// ChallengeAck — plain, since the responder never commits-then-reveals
    /// its half: by the time it picks nonce_r it has already received the
    /// initiator's commit, so there is nothing left for it to game.
    pub nonce_r: Option<[u8; 32]>,
    /// Responder only: the commit hash received in the initiator's
    /// Challenge, checked against the revealed nonce_i later.
    pub commit: Option<[u8; 32]>,
    pub code: Option<u32>,
    /// Held between "we signed" and "user confirmed the code" — released
    /// (sent) only on confirmation, per the design: nothing crosses the
    /// wire until the local user approves what they're looking at.
    pub pending_signature: Option<[u8; 64]>,
    /// initiator only — true once the local user has confirmed the pair code matches
    /// even if the peer signature has not arrived yet. Lets confirmation
    /// and the challenge response race — which ever finishes second finalizes
    pub code_confirmed: bool,
}

impl PairSession {
    pub fn new_initiator(addr: SocketAddr, peer_device_type: DeviceType) -> Self {
        Self {
            role: Role::Initiator,
            stage: PairStage::Dialing,
            started_at: Instant::now(),
            _peer_addr: addr,
            peer_public_key: None,
            peer_name: None,
            peer_device_type,
            nonce_i: None,
            nonce_r: None,
            commit: None,
            code: None,
            pending_signature: None,
            code_confirmed: false,
        }
    }

    pub fn new_responder(
        addr: SocketAddr,
        peer_public_key: [u8; 32],
        peer_name: String,
        peer_device_type: DeviceType,
    ) -> Self {
        Self {
            role: Role::Responder,
            stage: PairStage::AwaitingLocalApproval,
            started_at: Instant::now(),
            _peer_addr: addr,
            peer_public_key: Some(peer_public_key),
            peer_name: Some(peer_name),
            peer_device_type,
            nonce_i: None,
            nonce_r: None,
            commit: None,
            code: None,
            pending_signature: None,
            code_confirmed: false,
        }
    }

    pub fn is_expired(&self, ttl: Duration) -> bool {
        self.started_at.elapsed() > ttl
    }

    /// Order-independent so both sides compute the same code regardless of
    /// who's initiator — sorts the two public keys, and the two nonces,
    /// before hashing.
    ///
    /// Takes both nonces (not one) so that neither party alone determines
    /// the code: commit-then-reveal only closes the forgery if the final
    /// code actually depends on both contributions. A single-nonce version
    /// of this function is exactly what let an on-path party grind a
    /// matching code against a nonce it got to pick after seeing a target —
    /// see control::COMMIT_MISMATCH and the Challenge/ChallengeAck/Reveal
    /// exchange in device/manager/pair.rs.
    pub fn compute_code(
        nonce_i: &[u8; 32],
        nonce_r: &[u8; 32],
        pk_a: &[u8; 32],
        pk_b: &[u8; 32],
    ) -> u32 {
        let (first_pk, second_pk) = if pk_a <= pk_b {
            (pk_a, pk_b)
        } else {
            (pk_b, pk_a)
        };
        let (first_nonce, second_nonce) = if nonce_i <= nonce_r {
            (nonce_i, nonce_r)
        } else {
            (nonce_r, nonce_i)
        };
        let mut hasher = Sha256::new();
        hasher.update(first_nonce);
        hasher.update(second_nonce);
        hasher.update(first_pk);
        hasher.update(second_pk);
        let digest = hasher.finalize();
        u32::from_be_bytes(digest[0..4].try_into().unwrap()) % 1_000_000
    }

    /// The initiator's half of commit-then-reveal: a value it can publish
    /// now that locks in `nonce_i` without revealing it, so it cannot later
    /// swap `nonce_i` for a different one once it learns `nonce_r`.
    pub fn commit_to(nonce_i: &[u8; 32]) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(nonce_i);
        hasher.update(b"clipx-pair-commit-v1"); // domain-separate from compute_code's hashing
        hasher.finalize().into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectStage {
    Dialing,           // initiator only
    AwaitingSignature, // initiator: Challenge sent, waiting ChallengeResponse
    AwaitingAck,       // responder: signed, waiting Ack
}

#[derive(Debug)]
pub struct ConnectSession {
    pub role: Role,
    pub stage: ConnectStage,
    pub started_at: Instant,
    pub peer_addr: SocketAddr,
    pub nonce: Option<[u8; 32]>,
    pub retry_count: u8,
    /// The transport connection this session's handshake is bound to. `None`
    /// while an initiator is still dialing (no socket yet). Once set, every
    /// message for this session must arrive on this exact connection_id —
    /// this is what lets a duplicate simultaneous connection be told apart
    /// from the one actually carrying this handshake.
    pub connection_id: Option<String>,
}

impl ConnectSession {
    pub const MAX_RETRIES: u8 = 2;

    pub fn new_initiator(addr: SocketAddr) -> Self {
        Self {
            role: Role::Initiator,
            stage: ConnectStage::Dialing,
            started_at: Instant::now(),
            peer_addr: addr,
            nonce: None,
            retry_count: 0,
            connection_id: None,
        }
    }

    pub fn new_responder(addr: SocketAddr) -> Self {
        Self {
            role: Role::Responder,
            stage: ConnectStage::AwaitingAck,
            started_at: Instant::now(),
            peer_addr: addr,
            nonce: None,
            retry_count: 0,
            connection_id: None,
        }
    }

    pub fn is_expired(&self, ttl: Duration) -> bool {
        self.started_at.elapsed() > ttl
    }
}
