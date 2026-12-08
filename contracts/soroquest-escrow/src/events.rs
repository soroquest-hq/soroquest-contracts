// `Events::publish` is deprecated in favor of the `#[contractevent]` macro
// (soroban-sdk 30), but migrating the whole event schema is out of scope for
// this change; the manual-publish pattern documented in
// docs/architecture.md is kept as-is.
#![allow(deprecated)]

use soroban_sdk::{symbol_short, Address, Env, String};

/// Emitted when a new bounty is posted and funds enter escrow.
#[allow(clippy::too_many_arguments)]
pub fn emit_bounty_posted(
    env: &Env,
    bounty_id: u64,
    owner: &Address,
    amount: i128,
    token: &Address,
    claim_deadline: u64,
    arbiter: &Address,
    review_window: u64,
) {
    env.events().publish(
        (symbol_short!("posted"), bounty_id),
        (
            owner.clone(),
            amount,
            token.clone(),
            claim_deadline,
            arbiter.clone(),
            review_window,
        ),
    );
}

/// Emitted when a hunter claims an open bounty.
pub fn emit_bounty_claimed(env: &Env, bounty_id: u64, claimant: &Address) {
    env.events()
        .publish((symbol_short!("claimed"), bounty_id), claimant.clone());
}

/// Emitted when the claimant submits work for review.
pub fn emit_work_submitted(
    env: &Env,
    bounty_id: u64,
    claimant: &Address,
    link: &String,
    review_ends: u64,
) {
    env.events().publish(
        (symbol_short!("submitted"), bounty_id),
        (claimant.clone(), link.clone(), review_ends),
    );
}

/// Emitted on every `reject_work` call. `new_deadline` is the resulting
/// `claim_deadline` (first rejection) or `dispute_ends` (second rejection).
pub fn emit_work_rejected(env: &Env, bounty_id: u64, reason: &String, new_deadline: u64) {
    env.events().publish(
        (symbol_short!("rejected"), bounty_id),
        (reason.clone(), new_deadline),
    );
}

/// Emitted when a second rejection escalates a bounty to `Disputed`.
pub fn emit_bounty_disputed(env: &Env, bounty_id: u64, dispute_ends: u64) {
    env.events()
        .publish((symbol_short!("disputed"), bounty_id), dispute_ends);
}

/// Emitted when a dispute is resolved (by the arbiter or by an unresolved
/// split), with the amount each side actually received.
pub fn emit_dispute_resolved(env: &Env, bounty_id: u64, claimant_amount: i128, owner_amount: i128) {
    env.events().publish(
        (symbol_short!("resolved"), bounty_id),
        (claimant_amount, owner_amount),
    );
}

/// Emitted when the owner approves completion and funds are released to the
/// claimant. Also emitted by `release_after_review`.
pub fn emit_bounty_completed(env: &Env, bounty_id: u64, claimant: &Address, amount: i128) {
    env.events().publish(
        (symbol_short!("completed"), bounty_id),
        (claimant.clone(), amount),
    );
}

/// Emitted when the owner cancels a bounty and funds are returned.
pub fn emit_bounty_cancelled(env: &Env, bounty_id: u64, owner: &Address, amount: i128) {
    env.events().publish(
        (symbol_short!("cancelled"), bounty_id),
        (owner.clone(), amount),
    );
}
