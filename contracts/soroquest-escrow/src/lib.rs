#![no_std]

mod error;
mod events;
mod storage;

pub use error::SoroQuestError;
pub use storage::{Bounty, BountyStatus};

use soroban_sdk::{
    contract, contractimpl, token::Client as TokenClient, Address, Env, String, Vec,
};
use storage::{get_bounty, get_bounty_count, increment_bounty_count, save_bounty};

/// Ledgers per day at today's ~5s target ledger close time. Used only to
/// size the ledger-based bounds below in human terms; actual close time is
/// a network setting and can drift.
const LEDGERS_PER_DAY: u64 = 17_280;

/// `post_bounty`'s `claim_deadline` may not be further out than this.
const MAX_CLAIM_DEADLINE_LEDGERS: u64 = 60 * LEDGERS_PER_DAY; // ~60 days

/// `post_bounty`'s `review_window` floor ("testing" per spec).
const MIN_REVIEW_WINDOW_LEDGERS: u64 = 60;

/// `post_bounty`'s `review_window` ceiling.
const MAX_REVIEW_WINDOW_LEDGERS: u64 = 30 * LEDGERS_PER_DAY; // ~30 days

const MAX_TITLE_LEN: u32 = 100;
const MAX_DESCRIPTION_LEN: u32 = 1_000;
const MAX_LINK_LEN: u32 = 200;
const MAX_REASON_LEN: u32 = 500;

#[contract]
pub struct SoroQuestEscrow;

#[contractimpl]
impl SoroQuestEscrow {
    /// Post a new bounty. Transfers `amount` of `token` from `owner` into the contract.
    /// Returns the new bounty ID.
    ///
    /// `claim_deadline` must be in the future and no more than
    /// `MAX_CLAIM_DEADLINE_LEDGERS` ahead. `review_window` must be between
    /// `MIN_REVIEW_WINDOW_LEDGERS` and `MAX_REVIEW_WINDOW_LEDGERS`. `arbiter`
    /// must differ from `owner`.
    #[allow(clippy::too_many_arguments)]
    pub fn post_bounty(
        env: Env,
        owner: Address,
        title: String,
        description: String,
        amount: i128,
        token: Address,
        claim_deadline: u64,
        arbiter: Address,
        review_window: u64,
    ) -> Result<u64, SoroQuestError> {
        owner.require_auth();

        if amount <= 0 {
            return Err(SoroQuestError::InvalidAmount);
        }
        if title.len() > MAX_TITLE_LEN {
            return Err(SoroQuestError::TitleTooLong);
        }
        if description.len() > MAX_DESCRIPTION_LEN {
            return Err(SoroQuestError::DescriptionTooLong);
        }

        let now = env.ledger().sequence() as u64;
        if claim_deadline <= now {
            return Err(SoroQuestError::InvalidDeadline);
        }
        if claim_deadline > now + MAX_CLAIM_DEADLINE_LEDGERS {
            return Err(SoroQuestError::ClaimDeadlineTooFar);
        }
        if !(MIN_REVIEW_WINDOW_LEDGERS..=MAX_REVIEW_WINDOW_LEDGERS).contains(&review_window) {
            return Err(SoroQuestError::InvalidReviewWindow);
        }
        if arbiter == owner {
            return Err(SoroQuestError::ArbiterCannotBeOwner);
        }

        // Transfer token (e.g. USDC) from owner into contract escrow.
        let token_client = TokenClient::new(&env, &token);
        token_client.transfer(&owner, env.current_contract_address(), &amount);

        let id = increment_bounty_count(&env);
        let bounty = Bounty {
            id,
            owner: owner.clone(),
            title,
            description,
            amount,
            token: token.clone(),
            status: BountyStatus::Open,
            claimant: None,
            arbiter: arbiter.clone(),
            review_window,
            created_at: now,
            claim_deadline,
            review_ends: 0,
            dispute_ends: 0,
            rejection_count: 0,
            submission_link: None,
            last_rejection_reason: None,
        };
        save_bounty(&env, &bounty);
        events::emit_bounty_posted(
            &env,
            id,
            &owner,
            amount,
            &token,
            claim_deadline,
            &arbiter,
            review_window,
        );

        Ok(id)
    }

    /// Claim an open bounty. Marks it `Claimed` and records the claimant.
    /// By claiming, the claimant accepts the bounty's fixed `arbiter` and
    /// `review_window`.
    pub fn claim_bounty(env: Env, claimant: Address, bounty_id: u64) -> Result<(), SoroQuestError> {
        claimant.require_auth();

        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.status != BountyStatus::Open {
            return Err(SoroQuestError::BountyNotOpen);
        }
        let now = env.ledger().sequence() as u64;
        if now > bounty.claim_deadline {
            return Err(SoroQuestError::ClaimDeadlinePassed);
        }
        if bounty.owner == claimant {
            return Err(SoroQuestError::OwnerCannotClaimOwnBounty);
        }
        if bounty.arbiter == claimant {
            return Err(SoroQuestError::ClaimantCannotBeArbiter);
        }

        bounty.status = BountyStatus::Claimed;
        bounty.claimant = Some(claimant.clone());
        save_bounty(&env, &bounty);
        events::emit_bounty_claimed(&env, bounty_id, &claimant);

        Ok(())
    }

    /// Submit completed work for review. Only the claimant, only while
    /// `Claimed`, only by `claim_deadline`. Starts the review window.
    pub fn submit_work(
        env: Env,
        claimant: Address,
        bounty_id: u64,
        link: String,
    ) -> Result<(), SoroQuestError> {
        claimant.require_auth();

        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.status != BountyStatus::Claimed {
            return Err(SoroQuestError::BountyNotClaimed);
        }
        if bounty.claimant.as_ref() != Some(&claimant) {
            return Err(SoroQuestError::NotClaimant);
        }
        let now = env.ledger().sequence() as u64;
        if now > bounty.claim_deadline {
            return Err(SoroQuestError::ClaimDeadlinePassed);
        }
        if link.is_empty() {
            return Err(SoroQuestError::LinkRequired);
        }
        if link.len() > MAX_LINK_LEN {
            return Err(SoroQuestError::LinkTooLong);
        }

        bounty.status = BountyStatus::Submitted;
        bounty.review_ends = now + bounty.review_window;
        bounty.submission_link = Some(link.clone());
        save_bounty(&env, &bounty);
        events::emit_work_submitted(&env, bounty_id, &claimant, &link, bounty.review_ends);

        Ok(())
    }

    /// Approve completion. Releases escrowed funds to the claimant. Allowed
    /// from `Claimed`, `Submitted` or `Disputed`.
    pub fn approve_completion(
        env: Env,
        owner: Address,
        bounty_id: u64,
    ) -> Result<(), SoroQuestError> {
        owner.require_auth();

        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.owner != owner {
            return Err(SoroQuestError::NotOwner);
        }
        match bounty.status {
            BountyStatus::Claimed | BountyStatus::Submitted | BountyStatus::Disputed => {}
            _ => return Err(SoroQuestError::BountyNotApprovable),
        }

        let claimant = bounty
            .claimant
            .clone()
            .ok_or(SoroQuestError::BountyNotClaimed)?;

        // Update state before transferring tokens.
        bounty.status = BountyStatus::Completed;
        save_bounty(&env, &bounty);

        let token_client = TokenClient::new(&env, &bounty.token);
        token_client.transfer(&env.current_contract_address(), &claimant, &bounty.amount);
        events::emit_bounty_completed(&env, bounty_id, &claimant, bounty.amount);

        Ok(())
    }

    /// Reject a submission. Owner only, only while `Submitted`, only by
    /// `review_ends`. A non-empty `reason` is required.
    ///
    /// The first rejection returns the bounty to `Claimed` and extends
    /// `claim_deadline` to the later of its current value and
    /// `ledger + review_window`. The second rejection moves the bounty to
    /// `Disputed`, setting `dispute_ends = ledger + review_window`.
    pub fn reject_work(
        env: Env,
        owner: Address,
        bounty_id: u64,
        reason: String,
    ) -> Result<(), SoroQuestError> {
        owner.require_auth();

        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.owner != owner {
            return Err(SoroQuestError::NotOwner);
        }
        if bounty.status != BountyStatus::Submitted {
            return Err(SoroQuestError::BountyNotSubmitted);
        }
        let now = env.ledger().sequence() as u64;
        if now > bounty.review_ends {
            return Err(SoroQuestError::ReviewWindowOver);
        }
        if reason.is_empty() {
            return Err(SoroQuestError::ReasonRequired);
        }
        if reason.len() > MAX_REASON_LEN {
            return Err(SoroQuestError::ReasonTooLong);
        }

        bounty.rejection_count += 1;
        bounty.last_rejection_reason = Some(reason.clone());

        let new_deadline = if bounty.rejection_count == 1 {
            bounty.status = BountyStatus::Claimed;
            let extended = now + bounty.review_window;
            if extended > bounty.claim_deadline {
                bounty.claim_deadline = extended;
            }
            bounty.claim_deadline
        } else {
            bounty.status = BountyStatus::Disputed;
            bounty.dispute_ends = now + bounty.review_window;
            bounty.dispute_ends
        };

        let became_disputed = bounty.status == BountyStatus::Disputed;
        save_bounty(&env, &bounty);
        events::emit_work_rejected(&env, bounty_id, &reason, new_deadline);
        if became_disputed {
            events::emit_bounty_disputed(&env, bounty_id, bounty.dispute_ends);
        }

        Ok(())
    }

    /// Release escrowed funds to the claimant once the review window has
    /// elapsed without a decision. Permissionless; only while `Submitted`
    /// and only once `ledger > review_ends`.
    pub fn release_after_review(env: Env, bounty_id: u64) -> Result<(), SoroQuestError> {
        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.status != BountyStatus::Submitted {
            return Err(SoroQuestError::BountyNotSubmitted);
        }
        let now = env.ledger().sequence() as u64;
        if now <= bounty.review_ends {
            return Err(SoroQuestError::ReviewWindowNotOver);
        }

        let claimant = bounty
            .claimant
            .clone()
            .ok_or(SoroQuestError::BountyNotClaimed)?;

        bounty.status = BountyStatus::Completed;
        save_bounty(&env, &bounty);

        let token_client = TokenClient::new(&env, &bounty.token);
        token_client.transfer(&env.current_contract_address(), &claimant, &bounty.amount);
        events::emit_bounty_completed(&env, bounty_id, &claimant, bounty.amount);

        Ok(())
    }

    /// Resolve a dispute. Arbiter only, only while `Disputed`, only by
    /// `dispute_ends`. Pays the full amount to the claimant (ending
    /// `Completed`) or back to the owner (ending `Cancelled`).
    pub fn resolve_dispute(
        env: Env,
        arbiter: Address,
        bounty_id: u64,
        pay_claimant: bool,
    ) -> Result<(), SoroQuestError> {
        arbiter.require_auth();

        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.arbiter != arbiter {
            return Err(SoroQuestError::NotArbiter);
        }
        if bounty.status != BountyStatus::Disputed {
            return Err(SoroQuestError::BountyNotDisputed);
        }
        let now = env.ledger().sequence() as u64;
        if now > bounty.dispute_ends {
            return Err(SoroQuestError::DisputeWindowOver);
        }

        let claimant = bounty
            .claimant
            .clone()
            .ok_or(SoroQuestError::BountyNotClaimed)?;
        let owner = bounty.owner.clone();
        let amount = bounty.amount;

        let (claimant_amount, owner_amount, recipient, new_status) = if pay_claimant {
            (amount, 0, claimant, BountyStatus::Completed)
        } else {
            (0, amount, owner, BountyStatus::Cancelled)
        };

        bounty.status = new_status;
        save_bounty(&env, &bounty);

        let token_client = TokenClient::new(&env, &bounty.token);
        token_client.transfer(&env.current_contract_address(), &recipient, &amount);
        events::emit_dispute_resolved(&env, bounty_id, claimant_amount, owner_amount);

        Ok(())
    }

    /// Split an unresolved dispute 50/50 (any odd unit to the claimant) once
    /// the dispute window has elapsed without a decision. Permissionless;
    /// only while `Disputed` and only once `ledger > dispute_ends`. Ends
    /// `Completed`.
    pub fn split_unresolved(env: Env, bounty_id: u64) -> Result<(), SoroQuestError> {
        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.status != BountyStatus::Disputed {
            return Err(SoroQuestError::BountyNotDisputed);
        }
        let now = env.ledger().sequence() as u64;
        if now <= bounty.dispute_ends {
            return Err(SoroQuestError::DisputeWindowNotOver);
        }

        let claimant = bounty
            .claimant
            .clone()
            .ok_or(SoroQuestError::BountyNotClaimed)?;
        let owner = bounty.owner.clone();
        let amount = bounty.amount;

        let owner_share = amount / 2;
        let claimant_share = amount - owner_share; // odd unit goes to the claimant

        bounty.status = BountyStatus::Completed;
        save_bounty(&env, &bounty);

        let token_client = TokenClient::new(&env, &bounty.token);
        if owner_share > 0 {
            token_client.transfer(&env.current_contract_address(), &owner, &owner_share);
        }
        if claimant_share > 0 {
            token_client.transfer(&env.current_contract_address(), &claimant, &claimant_share);
        }
        events::emit_dispute_resolved(&env, bounty_id, claimant_share, owner_share);

        Ok(())
    }

    /// Cancel a bounty. Returns escrowed funds to the owner.
    ///
    /// Allowed when:
    /// - Status is `Open` (always).
    /// - Status is `Claimed` and `claim_deadline` has passed.
    ///
    /// Never allowed from `Submitted` or `Disputed`.
    pub fn cancel_bounty(env: Env, owner: Address, bounty_id: u64) -> Result<(), SoroQuestError> {
        owner.require_auth();

        let mut bounty = get_bounty(&env, bounty_id)?;

        if bounty.owner != owner {
            return Err(SoroQuestError::NotOwner);
        }

        match bounty.status {
            BountyStatus::Open => {} // always cancellable
            BountyStatus::Claimed => {
                if env.ledger().sequence() as u64 <= bounty.claim_deadline {
                    return Err(SoroQuestError::DeadlineNotPassed);
                }
            }
            _ => return Err(SoroQuestError::BountyNotOpen),
        }

        bounty.status = BountyStatus::Cancelled;
        bounty.claimant = None;
        save_bounty(&env, &bounty);

        let token_client = TokenClient::new(&env, &bounty.token);
        token_client.transfer(&env.current_contract_address(), &owner, &bounty.amount);
        events::emit_bounty_cancelled(&env, bounty_id, &owner, bounty.amount);

        Ok(())
    }

    /// Get a single bounty by ID.
    pub fn get_bounty(env: Env, bounty_id: u64) -> Result<Bounty, SoroQuestError> {
        get_bounty(&env, bounty_id)
    }

    /// List bounties in `[start_id, start_id + limit)`, optionally filtered
    /// by status. Reads a bounded ID range (at most `limit`, capped at 50,
    /// entries) rather than scanning every bounty ever posted.
    pub fn list_bounties(
        env: Env,
        status: Option<BountyStatus>,
        start_id: u64,
        limit: u64,
    ) -> Vec<Bounty> {
        let limit = if limit > 50 { 50 } else { limit };
        let mut results = Vec::new(&env);

        if start_id == 0 || limit == 0 {
            return results;
        }

        let count = get_bounty_count(&env);
        if start_id > count {
            return results;
        }

        let end_id = start_id.saturating_add(limit - 1).min(count);
        for id in start_id..=end_id {
            if let Ok(bounty) = get_bounty(&env, id) {
                let matches = match &status {
                    Some(s) => bounty.status == *s,
                    None => true,
                };
                if matches {
                    results.push_back(bounty);
                }
            }
        }
        results
    }

    /// Get the total number of bounties ever posted.
    pub fn get_bounty_count(env: Env) -> u64 {
        get_bounty_count(&env)
    }
}

#[cfg(test)]
mod test;
