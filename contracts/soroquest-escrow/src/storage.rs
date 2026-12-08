use crate::error::SoroQuestError;
use soroban_sdk::{contracttype, Address, Env, String};

/// Current lifecycle state of a bounty.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BountyStatus {
    Open,
    Claimed,
    Submitted,
    Disputed,
    Completed,
    Cancelled,
}

/// On-chain representation of a bounty.
#[contracttype]
#[derive(Clone, Debug)]
pub struct Bounty {
    pub id: u64,
    pub owner: Address,
    pub title: String,
    pub description: String,
    pub amount: i128,
    pub token: Address,
    pub status: BountyStatus,
    pub claimant: Option<Address>,
    /// Trusted third party who resolves a dispute. Fixed at `post_bounty`
    /// time; the claimant accepts it (and `review_window`) by claiming.
    pub arbiter: Address,
    /// Ledgers given to the owner to review a submission (or resubmission)
    /// before `release_after_review` / dispute escalation becomes possible.
    pub review_window: u64,
    pub created_at: u64,
    /// Ledger sequence by which the bounty must be claimed and, once
    /// claimed, by which work must be submitted. Required to be set in the
    /// future at post time (see `MAX_CLAIM_DEADLINE_LEDGERS`); a first
    /// rejection can push it further out.
    pub claim_deadline: u64,
    /// Ledger sequence after which `release_after_review` becomes callable.
    /// `0` until `submit_work` sets it.
    pub review_ends: u64,
    /// Ledger sequence after which `split_unresolved` becomes callable.
    /// `0` until a second rejection sets it.
    pub dispute_ends: u64,
    /// How many times `reject_work` has been called for this bounty. The
    /// first rejection returns the bounty to `Claimed`; the second moves it
    /// to `Disputed`.
    pub rejection_count: u32,
    /// Link to the claimant's most recent submission, set by `submit_work`.
    pub submission_link: Option<String>,
    /// Reason given for the most recent rejection, set by `reject_work`.
    pub last_rejection_reason: Option<String>,
}

/// Persistent storage keys.
#[contracttype]
pub enum StorageKey {
    BountyCount,
    Bounty(u64),
}

/// Maximum TTL extension a single `extend_ttl` call may request, in ledgers.
/// This is a network setting (validators can change it), not a contract
/// constant: ~3,110,400 ledgers (~180 days at today's ~5s ledger close time)
/// is the documented Mainnet value as of Protocol 29 (checked 2026-10-22,
/// https://developers.stellar.org/docs/build/guides/storage/storage-strategies).
/// Verify with `stellar network settings --network <net>` before deploying
/// to a network whose actual max might differ, and lower this constant if
/// it is smaller there.
///
/// This exactly covers the longest defined bounty lifecycle: a
/// `claim_deadline` capped at `MAX_CLAIM_DEADLINE_LEDGERS` (60 days)
/// followed by up to four `MAX_REVIEW_WINDOW_LEDGERS`-long windows (30 days
/// each: the first review, the resubmission window after a first rejection,
/// the second review, and the dispute window after a second rejection) sums
/// to exactly 180 days. Because every write re-extends the TTL from the
/// current ledger, and the gap between any two writes on that path is far
/// smaller than this constant, a live bounty cannot be archived during its
/// longest possible lifecycle.
pub const LEDGER_TTL_EXTENSION: u32 = 3_110_400;

// ---------------------------------------------------------------------------
// Storage helpers
// ---------------------------------------------------------------------------

/// Extends the contract instance's own TTL. Instance storage (used here only
/// to host the WASM executable and contract metadata) has a TTL separate
/// from the per-key persistent extensions below, so it is bumped on every
/// write too.
fn touch_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(LEDGER_TTL_EXTENSION, LEDGER_TTL_EXTENSION);
}

pub fn get_bounty_count(env: &Env) -> u64 {
    env.storage()
        .persistent()
        .get(&StorageKey::BountyCount)
        .unwrap_or(0)
}

pub fn increment_bounty_count(env: &Env) -> u64 {
    let count = get_bounty_count(env) + 1;
    env.storage()
        .persistent()
        .set(&StorageKey::BountyCount, &count);
    env.storage().persistent().extend_ttl(
        &StorageKey::BountyCount,
        LEDGER_TTL_EXTENSION,
        LEDGER_TTL_EXTENSION,
    );
    touch_instance(env);
    count
}

pub fn get_bounty(env: &Env, id: u64) -> Result<Bounty, SoroQuestError> {
    env.storage()
        .persistent()
        .get(&StorageKey::Bounty(id))
        .ok_or(SoroQuestError::BountyNotFound)
}

pub fn save_bounty(env: &Env, bounty: &Bounty) {
    env.storage()
        .persistent()
        .set(&StorageKey::Bounty(bounty.id), bounty);
    env.storage().persistent().extend_ttl(
        &StorageKey::Bounty(bounty.id),
        LEDGER_TTL_EXTENSION,
        LEDGER_TTL_EXTENSION,
    );
    touch_instance(env);
}
