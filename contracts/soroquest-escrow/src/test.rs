#![cfg(test)]

extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events, Ledger, MockAuth, MockAuthInvoke},
    token::{Client as TokenClient, StellarAssetClient as TokenAdminClient},
    Address, Env, IntoVal, String,
};

// ---------------------------------------------------------------------------
// Shared fixtures
// ---------------------------------------------------------------------------

const START: u64 = 1_000;
const WINDOW: u64 = 100; // review_window: within [60, MAX_REVIEW_WINDOW_LEDGERS]
const DEADLINE_OFFSET: u64 = 500; // claim_deadline = START + DEADLINE_OFFSET

fn create_token<'a>(env: &'a Env, admin: &Address) -> (TokenClient<'a>, TokenAdminClient<'a>) {
    let token_addr = env.register_stellar_asset_contract_v2(admin.clone());
    (
        TokenClient::new(env, &token_addr.address()),
        TokenAdminClient::new(env, &token_addr.address()),
    )
}

/// Normal setup: auth always succeeds (`env.mock_all_auths`), ledger starts
/// at `START`. Used by every test that isn't specifically exercising the
/// real authorization layer.
fn setup() -> (Env, SoroQuestEscrowClient<'static>) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger()
        .with_mut(|li| li.sequence_number = START as u32);
    let contract_id = env.register(SoroQuestEscrow, ());
    let client = SoroQuestEscrowClient::new(&env, &contract_id);
    (env, client)
}

/// Setup with no blanket auth mocking at all, so each call's authorization
/// must be configured explicitly (or left unconfigured, to prove a call is
/// rejected without it). Used by the `*_requires_real_auth` tests below.
fn setup_real_auth() -> (Env, SoroQuestEscrowClient<'static>) {
    let env = Env::default();
    env.ledger()
        .with_mut(|li| li.sequence_number = START as u32);
    let contract_id = env.register(SoroQuestEscrow, ());
    let client = SoroQuestEscrowClient::new(&env, &contract_id);
    (env, client)
}

fn txt(env: &Env, s: &str) -> String {
    String::from_str(env, s)
}

/// Posts a bounty with standard, valid, non-boundary defaults. Returns its ID.
#[allow(clippy::too_many_arguments)]
fn post_default(
    env: &Env,
    client: &SoroQuestEscrowClient,
    owner: &Address,
    arbiter: &Address,
    token: &Address,
    amount: i128,
) -> u64 {
    client.post_bounty(
        owner,
        &txt(env, "Task"),
        &txt(env, "Desc"),
        &amount,
        token,
        &(START + DEADLINE_OFFSET),
        arbiter,
        &WINDOW,
    )
}

/// Standard four actors: admin (token issuer), owner, claimant, arbiter.
struct Actors {
    admin: Address,
    owner: Address,
    claimant: Address,
    arbiter: Address,
    other: Address,
}

fn actors(env: &Env) -> Actors {
    Actors {
        admin: Address::generate(env),
        owner: Address::generate(env),
        claimant: Address::generate(env),
        arbiter: Address::generate(env),
        other: Address::generate(env),
    }
}

fn set_ledger(env: &Env, seq: u64) {
    env.ledger().with_mut(|li| li.sequence_number = seq as u32);
}

/// Drives a bounty from `Open` all the way to `Disputed` via two
/// submit/reject cycles. Returns (review_ends_1, claim_deadline_after_reject1,
/// review_ends_2, dispute_ends).
fn drive_to_disputed(
    env: &Env,
    client: &SoroQuestEscrowClient,
    owner: &Address,
    claimant: &Address,
    id: u64,
) -> (u64, u64, u64, u64) {
    client.claim_bounty(claimant, &id);
    client.submit_work(claimant, &id, &txt(env, "https://example.com/v1"));
    let review_ends_1 = client.get_bounty(&id).review_ends;
    client.reject_work(owner, &id, &txt(env, "not good enough"));
    let claim_deadline_after_reject1 = client.get_bounty(&id).claim_deadline;
    client.submit_work(claimant, &id, &txt(env, "https://example.com/v2"));
    let review_ends_2 = client.get_bounty(&id).review_ends;
    client.reject_work(owner, &id, &txt(env, "still not good"));
    let dispute_ends = client.get_bounty(&id).dispute_ends;
    (
        review_ends_1,
        claim_deadline_after_reject1,
        review_ends_2,
        dispute_ends,
    )
}

// ---------------------------------------------------------------------------
// post_bounty
// ---------------------------------------------------------------------------

#[test]
fn test_post_bounty() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);

    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);

    assert_eq!(id, 1);
    assert_eq!(token.balance(&a.owner), 500);
    assert_eq!(token.balance(&client.address), 500);

    let bounty = client.get_bounty(&1);
    assert_eq!(bounty.owner, a.owner);
    assert_eq!(bounty.arbiter, a.arbiter);
    assert_eq!(bounty.review_window, WINDOW);
    assert_eq!(bounty.claim_deadline, START + DEADLINE_OFFSET);
    assert_eq!(bounty.status, BountyStatus::Open);
    assert_eq!(bounty.rejection_count, 0);
    assert_eq!(bounty.submission_link, None);
}

#[test]
fn test_post_zero_amount() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &0,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::InvalidAmount)));
}

#[test]
fn test_post_title_too_long() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);
    let long_title = "x".repeat(101);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, &long_title),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::TitleTooLong)));
}

#[test]
fn test_post_description_too_long() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);
    let long_desc = "x".repeat(1001);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, &long_desc),
        &500,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::DescriptionTooLong)));
}

#[test]
fn test_post_deadline_not_future() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);

    // Exactly `now` is not in the future.
    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &START,
        &a.arbiter,
        &WINDOW,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::InvalidDeadline)));
}

#[test]
fn test_post_deadline_too_far() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &500);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + MAX_CLAIM_DEADLINE_LEDGERS + 1),
        &a.arbiter,
        &WINDOW,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::ClaimDeadlineTooFar)));

    // Exactly at the cap is allowed.
    let id = client.post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + MAX_CLAIM_DEADLINE_LEDGERS),
        &a.arbiter,
        &WINDOW,
    );
    assert_eq!(
        client.get_bounty(&id).claim_deadline,
        START + MAX_CLAIM_DEADLINE_LEDGERS
    );
}

#[test]
fn test_post_review_window_too_short() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &59,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::InvalidReviewWindow)));
}

#[test]
fn test_post_review_window_too_long() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &(MAX_REVIEW_WINDOW_LEDGERS + 1),
    );
    assert_eq!(result, Err(Ok(SoroQuestError::InvalidReviewWindow)));
}

#[test]
fn test_post_arbiter_cannot_be_owner() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);

    let result = client.try_post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.owner,
        &WINDOW,
    );
    assert_eq!(result, Err(Ok(SoroQuestError::ArbiterCannotBeOwner)));
}

// ---------------------------------------------------------------------------
// claim_bounty
// ---------------------------------------------------------------------------

#[test]
fn test_claim_owner_cannot_claim_own_bounty() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);

    let result = client.try_claim_bounty(&a.owner, &id);
    assert_eq!(result, Err(Ok(SoroQuestError::OwnerCannotClaimOwnBounty)));
}

#[test]
fn test_claim_arbiter_cannot_claim() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);

    let result = client.try_claim_bounty(&a.arbiter, &id);
    assert_eq!(result, Err(Ok(SoroQuestError::ClaimantCannotBeArbiter)));
}

#[test]
fn test_claim_deadline_boundary() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    let deadline = client.get_bounty(&id).claim_deadline;

    set_ledger(&env, deadline);
    // Exactly at the deadline is still allowed.
    client.claim_bounty(&a.claimant, &id);
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Claimed);
}

#[test]
fn test_claim_deadline_boundary_exceeded() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    let deadline = client.get_bounty(&id).claim_deadline;

    set_ledger(&env, deadline + 1);
    let result = client.try_claim_bounty(&a.claimant, &id);
    assert_eq!(result, Err(Ok(SoroQuestError::ClaimDeadlinePassed)));
}

// ---------------------------------------------------------------------------
// submit_work
// ---------------------------------------------------------------------------

#[test]
fn test_submit_work_success() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    client.claim_bounty(&a.claimant, &id);

    let now = env.ledger().sequence() as u64;
    client.submit_work(&a.claimant, &id, &txt(&env, "https://example.com/pr/1"));

    let bounty = client.get_bounty(&id);
    assert_eq!(bounty.status, BountyStatus::Submitted);
    assert_eq!(bounty.review_ends, now + WINDOW);
    assert_eq!(
        bounty.submission_link,
        Some(txt(&env, "https://example.com/pr/1"))
    );
}

#[test]
fn test_submit_work_not_claimant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    client.claim_bounty(&a.claimant, &id);

    // `other` legitimately authorizes themselves, but never claimed this bounty.
    let result = client.try_submit_work(&a.other, &id, &txt(&env, "link"));
    assert_eq!(result, Err(Ok(SoroQuestError::NotClaimant)));
}

#[test]
fn test_submit_work_deadline_boundary() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    client.claim_bounty(&a.claimant, &id);
    let deadline = client.get_bounty(&id).claim_deadline;

    set_ledger(&env, deadline);
    client.submit_work(&a.claimant, &id, &txt(&env, "link"));
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Submitted);
}

#[test]
fn test_submit_work_deadline_boundary_exceeded() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    client.claim_bounty(&a.claimant, &id);
    let deadline = client.get_bounty(&id).claim_deadline;

    set_ledger(&env, deadline + 1);
    let result = client.try_submit_work(&a.claimant, &id, &txt(&env, "link"));
    assert_eq!(result, Err(Ok(SoroQuestError::ClaimDeadlinePassed)));
}

#[test]
fn test_submit_work_link_too_long() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    client.claim_bounty(&a.claimant, &id);
    let long_link = "x".repeat(201);

    let result = client.try_submit_work(&a.claimant, &id, &txt(&env, &long_link));
    assert_eq!(result, Err(Ok(SoroQuestError::LinkTooLong)));
}

#[test]
fn test_submit_work_link_required() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 500);
    client.claim_bounty(&a.claimant, &id);

    let result = client.try_submit_work(&a.claimant, &id, &txt(&env, ""));
    assert_eq!(result, Err(Ok(SoroQuestError::LinkRequired)));
}

// ---------------------------------------------------------------------------
// approve_completion
// ---------------------------------------------------------------------------

#[test]
fn test_approve_from_claimed_pays_claimant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);

    client.approve_completion(&a.owner, &id);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
    assert_eq!(token.balance(&a.claimant), 1000);
    assert_eq!(token.balance(&client.address), 0);
}

#[test]
fn test_approve_from_submitted_pays_claimant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "link"));

    client.approve_completion(&a.owner, &id);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
    assert_eq!(token.balance(&a.claimant), 1000);
}

#[test]
fn test_approve_from_disputed_pays_claimant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Disputed);

    client.approve_completion(&a.owner, &id);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
    assert_eq!(token.balance(&a.claimant), 1000);
}

#[test]
fn test_approve_non_owner_business_check() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);

    let result = client.try_approve_completion(&a.other, &id);
    assert_eq!(result, Err(Ok(SoroQuestError::NotOwner)));
}

// ---------------------------------------------------------------------------
// reject_work
// ---------------------------------------------------------------------------

#[test]
fn test_reject_first_returns_to_claimed_and_extends_deadline() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    // A short claim_deadline so that review_ends + WINDOW ends up later than it
    // (the "later of" rule's extension branch actually triggers).
    let id = client.post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + 150),
        &a.arbiter,
        &WINDOW,
    );
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));
    let review_ends = client.get_bounty(&id).review_ends;

    set_ledger(&env, review_ends); // boundary: exactly at review_ends is still allowed
    client.reject_work(&a.owner, &id, &txt(&env, "needs more work"));

    let bounty = client.get_bounty(&id);
    assert_eq!(bounty.status, BountyStatus::Claimed);
    assert_eq!(bounty.rejection_count, 1);
    assert_eq!(
        bounty.last_rejection_reason,
        Some(txt(&env, "needs more work"))
    );
    // original claim_deadline (START + 150) < review_ends + WINDOW, so it extends.
    assert_eq!(bounty.claim_deadline, review_ends + WINDOW);
}

#[test]
fn test_reject_first_keeps_longer_existing_deadline() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    // A long claim_deadline, far beyond review_ends + WINDOW.
    let id = client.post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + 100_000),
        &a.arbiter,
        &WINDOW,
    );
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));

    client.reject_work(&a.owner, &id, &txt(&env, "needs more work"));

    let bounty = client.get_bounty(&id);
    assert_eq!(bounty.claim_deadline, START + 100_000); // unchanged: it was already later
}

#[test]
fn test_reject_second_moves_to_disputed() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);

    let (_, _, review_ends_2, dispute_ends) =
        drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    let bounty = client.get_bounty(&id);
    assert_eq!(bounty.status, BountyStatus::Disputed);
    assert_eq!(bounty.rejection_count, 2);
    // drive_to_disputed never advances the ledger between submit_work and
    // reject_work, so both review_ends_2 and dispute_ends are computed from
    // the same `now` + WINDOW and end up equal.
    assert_eq!(dispute_ends, review_ends_2);
}

#[test]
fn test_reject_requires_reason() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));

    let result = client.try_reject_work(&a.owner, &id, &txt(&env, ""));
    assert_eq!(result, Err(Ok(SoroQuestError::ReasonRequired)));
}

#[test]
fn test_reject_reason_too_long() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));
    let long_reason = "x".repeat(501);

    let result = client.try_reject_work(&a.owner, &id, &txt(&env, &long_reason));
    assert_eq!(result, Err(Ok(SoroQuestError::ReasonTooLong)));
}

#[test]
fn test_reject_non_owner_business_check() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));

    let result = client.try_reject_work(&a.other, &id, &txt(&env, "no"));
    assert_eq!(result, Err(Ok(SoroQuestError::NotOwner)));
}

#[test]
fn test_reject_review_window_boundary_exceeded() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));
    let review_ends = client.get_bounty(&id).review_ends;

    // Once review_ends has passed, the owner can no longer reject (or cancel: see
    // test_submitted_forbidden_transitions for cancel_bounty on a Submitted bounty).
    set_ledger(&env, review_ends + 1);
    let result = client.try_reject_work(&a.owner, &id, &txt(&env, "too late"));
    assert_eq!(result, Err(Ok(SoroQuestError::ReviewWindowOver)));
}

// ---------------------------------------------------------------------------
// release_after_review
// ---------------------------------------------------------------------------

#[test]
fn test_release_after_review_window_not_over() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));
    let review_ends = client.get_bounty(&id).review_ends;

    set_ledger(&env, review_ends); // exactly at review_ends: not yet over
    let result = client.try_release_after_review(&id);
    assert_eq!(result, Err(Ok(SoroQuestError::ReviewWindowNotOver)));
}

#[test]
fn test_release_after_review_success_is_permissionless() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    client.mock_all_auths().claim_bounty(&a.claimant, &id);
    client
        .mock_all_auths()
        .submit_work(&a.claimant, &id, &txt(&env, "v1"));
    let review_ends = client.get_bounty(&id).review_ends;

    set_ledger(&env, review_ends + 1);
    // No auth configured for anyone at all: proves the function needs none.
    client.release_after_review(&id);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
    assert_eq!(token.balance(&a.claimant), 1000);
}

// ---------------------------------------------------------------------------
// resolve_dispute
// ---------------------------------------------------------------------------

#[test]
fn test_resolve_dispute_pay_claimant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    client.resolve_dispute(&a.arbiter, &id, &true);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
    assert_eq!(token.balance(&a.claimant), 1000);
    assert_eq!(token.balance(&a.owner), 0);
}

#[test]
fn test_resolve_dispute_pay_owner() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    client.resolve_dispute(&a.arbiter, &id, &false);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Cancelled);
    assert_eq!(token.balance(&a.owner), 1000);
    assert_eq!(token.balance(&a.claimant), 0);
}

#[test]
fn test_resolve_dispute_not_arbiter_business_check() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    let result = client.try_resolve_dispute(&a.other, &id, &true);
    assert_eq!(result, Err(Ok(SoroQuestError::NotArbiter)));
}

#[test]
fn test_resolve_dispute_window_boundary_exceeded() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    let (_, _, _, dispute_ends) = drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    set_ledger(&env, dispute_ends); // exactly at dispute_ends is still allowed
    client.resolve_dispute(&a.arbiter, &id, &true);
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
}

#[test]
fn test_resolve_dispute_after_window_rejected() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    let (_, _, _, dispute_ends) = drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    set_ledger(&env, dispute_ends + 1);
    let result = client.try_resolve_dispute(&a.arbiter, &id, &true);
    assert_eq!(result, Err(Ok(SoroQuestError::DisputeWindowOver)));
}

// ---------------------------------------------------------------------------
// split_unresolved
// ---------------------------------------------------------------------------

#[test]
fn test_split_unresolved_window_not_over() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    let (_, _, _, dispute_ends) = drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    set_ledger(&env, dispute_ends); // exactly at dispute_ends: not yet over
    let result = client.try_split_unresolved(&id);
    assert_eq!(result, Err(Ok(SoroQuestError::DisputeWindowNotOver)));
}

#[test]
fn test_split_unresolved_even_amount() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    let (_, _, _, dispute_ends) = drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    set_ledger(&env, dispute_ends + 1);
    client.split_unresolved(&id);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
    assert_eq!(token.balance(&a.owner), 500);
    assert_eq!(token.balance(&a.claimant), 500);
}

#[test]
fn test_split_unresolved_odd_amount_gives_extra_unit_to_claimant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1001);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1001);
    let (_, _, _, dispute_ends) = drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    set_ledger(&env, dispute_ends + 1);
    client.split_unresolved(&id);

    assert_eq!(token.balance(&a.owner), 500);
    assert_eq!(token.balance(&a.claimant), 501);
    assert_eq!(token.balance(&a.owner) + token.balance(&a.claimant), 1001);
}

#[test]
fn test_split_unresolved_is_permissionless() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    client.mock_all_auths().claim_bounty(&a.claimant, &id);
    client
        .mock_all_auths()
        .submit_work(&a.claimant, &id, &txt(&env, "v1"));
    client
        .mock_all_auths()
        .reject_work(&a.owner, &id, &txt(&env, "no"));
    client
        .mock_all_auths()
        .submit_work(&a.claimant, &id, &txt(&env, "v2"));
    client
        .mock_all_auths()
        .reject_work(&a.owner, &id, &txt(&env, "no again"));
    let dispute_ends = client.get_bounty(&id).dispute_ends;

    set_ledger(&env, dispute_ends + 1);
    // No auth configured for anyone at all: proves the function needs none.
    client.split_unresolved(&id);

    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);
}

// ---------------------------------------------------------------------------
// cancel_bounty
// ---------------------------------------------------------------------------

#[test]
fn test_cancel_open_bounty() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);

    client.cancel_bounty(&a.owner, &id);

    let bounty = client.get_bounty(&id);
    assert_eq!(bounty.status, BountyStatus::Cancelled);
    assert_eq!(token.balance(&a.owner), 1000);
    assert_eq!(token.balance(&client.address), 0);
}

#[test]
fn test_cancel_claimed_before_deadline_rejected() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);

    let result = client.try_cancel_bounty(&a.owner, &id);
    assert_eq!(result, Err(Ok(SoroQuestError::DeadlineNotPassed)));
}

#[test]
fn test_cancel_claimed_after_deadline() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    let deadline = client.get_bounty(&id).claim_deadline;

    set_ledger(&env, deadline + 1);
    client.cancel_bounty(&a.owner, &id);

    let bounty = client.get_bounty(&id);
    assert_eq!(bounty.status, BountyStatus::Cancelled);
    assert_eq!(bounty.claimant, None);
    assert_eq!(token.balance(&a.owner), 1000);
}

#[test]
fn test_cancel_non_owner_business_check() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);

    let result = client.try_cancel_bounty(&a.other, &id);
    assert_eq!(result, Err(Ok(SoroQuestError::NotOwner)));
}

// ---------------------------------------------------------------------------
// Forbidden-transition matrices: every function that is NOT allowed from a
// given state, for every state. (Allowed transitions are exercised above
// and in the dedicated success tests for each function.)
// ---------------------------------------------------------------------------

#[test]
fn test_open_forbidden_transitions() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);

    assert_eq!(
        client.try_submit_work(&a.claimant, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotClaimed))
    );
    assert_eq!(
        client.try_reject_work(&a.owner, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_release_after_review(&id),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_resolve_dispute(&a.arbiter, &id, &true),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_split_unresolved(&id),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_approve_completion(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotApprovable))
    );
}

#[test]
fn test_claimed_forbidden_transitions() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);

    assert_eq!(
        client.try_claim_bounty(&a.other, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_reject_work(&a.owner, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_release_after_review(&id),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_resolve_dispute(&a.arbiter, &id, &true),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_split_unresolved(&id),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
}

#[test]
fn test_submitted_forbidden_transitions() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.submit_work(&a.claimant, &id, &txt(&env, "v1"));

    assert_eq!(
        client.try_claim_bounty(&a.other, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_submit_work(&a.claimant, &id, &txt(&env, "v2")),
        Err(Ok(SoroQuestError::BountyNotClaimed))
    );
    assert_eq!(
        client.try_resolve_dispute(&a.arbiter, &id, &true),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_split_unresolved(&id),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    // Owner cannot cancel a Submitted bounty, including once the review
    // window has passed (cancel_bounty only ever allows Open or
    // post-deadline Claimed; Submitted is never cancellable).
    assert_eq!(
        client.try_cancel_bounty(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    let review_ends = client.get_bounty(&id).review_ends;
    set_ledger(&env, review_ends + 1);
    assert_eq!(
        client.try_cancel_bounty(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
}

#[test]
fn test_disputed_forbidden_transitions() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    assert_eq!(
        client.try_claim_bounty(&a.other, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_submit_work(&a.claimant, &id, &txt(&env, "v3")),
        Err(Ok(SoroQuestError::BountyNotClaimed))
    );
    assert_eq!(
        client.try_reject_work(&a.owner, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_release_after_review(&id),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_cancel_bounty(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
}

#[test]
fn test_completed_forbidden_transitions() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.claim_bounty(&a.claimant, &id);
    client.approve_completion(&a.owner, &id);

    assert_eq!(
        client.try_claim_bounty(&a.other, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_submit_work(&a.claimant, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotClaimed))
    );
    assert_eq!(
        client.try_reject_work(&a.owner, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_release_after_review(&id),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_resolve_dispute(&a.arbiter, &id, &true),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_split_unresolved(&id),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_cancel_bounty(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_approve_completion(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotApprovable))
    );
}

#[test]
fn test_cancelled_forbidden_transitions() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    client.cancel_bounty(&a.owner, &id);

    assert_eq!(
        client.try_claim_bounty(&a.other, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_submit_work(&a.claimant, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotClaimed))
    );
    assert_eq!(
        client.try_reject_work(&a.owner, &id, &txt(&env, "x")),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_release_after_review(&id),
        Err(Ok(SoroQuestError::BountyNotSubmitted))
    );
    assert_eq!(
        client.try_resolve_dispute(&a.arbiter, &id, &true),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_split_unresolved(&id),
        Err(Ok(SoroQuestError::BountyNotDisputed))
    );
    assert_eq!(
        client.try_cancel_bounty(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotOpen))
    );
    assert_eq!(
        client.try_approve_completion(&a.owner, &id),
        Err(Ok(SoroQuestError::BountyNotApprovable))
    );
}

// ---------------------------------------------------------------------------
// Real authorization checks (not just mock_all_auths): each state-changing,
// permissioned function is called with zero authorization configured for
// anyone. If the function's require_auth() is really enforced by the host,
// it must panic regardless of what business-logic checks would otherwise
// conclude.
// ---------------------------------------------------------------------------

#[test]
#[should_panic]
fn test_post_bounty_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, _) = create_token(&env, &a.admin);

    client.post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &500,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
}

#[test]
#[should_panic]
fn test_claim_bounty_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );

    client.claim_bounty(&a.claimant, &id);
}

#[test]
#[should_panic]
fn test_submit_work_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    client.mock_all_auths().claim_bounty(&a.claimant, &id);

    client.submit_work(&a.claimant, &id, &txt(&env, "link"));
}

#[test]
#[should_panic]
fn test_approve_completion_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    client.mock_all_auths().claim_bounty(&a.claimant, &id);

    client.approve_completion(&a.owner, &id);
}

#[test]
#[should_panic]
fn test_reject_work_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    client.mock_all_auths().claim_bounty(&a.claimant, &id);
    client
        .mock_all_auths()
        .submit_work(&a.claimant, &id, &txt(&env, "link"));

    client.reject_work(&a.owner, &id, &txt(&env, "no"));
}

#[test]
#[should_panic]
fn test_cancel_bounty_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );

    client.cancel_bounty(&a.owner, &id);
}

#[test]
#[should_panic]
fn test_resolve_dispute_requires_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );
    client.mock_all_auths().claim_bounty(&a.claimant, &id);
    client
        .mock_all_auths()
        .submit_work(&a.claimant, &id, &txt(&env, "v1"));
    client
        .mock_all_auths()
        .reject_work(&a.owner, &id, &txt(&env, "no"));
    client
        .mock_all_auths()
        .submit_work(&a.claimant, &id, &txt(&env, "v2"));
    client
        .mock_all_auths()
        .reject_work(&a.owner, &id, &txt(&env, "no again"));

    client.resolve_dispute(&a.arbiter, &id, &true);
}

// Also demonstrates the real auth check in its MockAuth form (an explicit
// authorization tree for the correct address, used to invoke as a different,
// unauthorized one): `other` is never granted any authorization entry, so
// `other.require_auth()` inside `cancel_bounty` must fail even though an
// unrelated address (`owner`) *is* mocked for a *different* invocation.
#[test]
#[should_panic]
fn test_cancel_bounty_wrong_identity_rejected_by_real_auth() {
    let (env, client) = setup_real_auth();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mock_all_auths().mint(&a.owner, &1000);
    let id = client.mock_all_auths().post_bounty(
        &a.owner,
        &txt(&env, "Task"),
        &txt(&env, "Desc"),
        &1000,
        &token.address,
        &(START + DEADLINE_OFFSET),
        &a.arbiter,
        &WINDOW,
    );

    client
        .mock_auths(&[MockAuth {
            address: &a.owner,
            invoke: &MockAuthInvoke {
                contract: &client.address,
                fn_name: "cancel_bounty",
                args: (a.owner.clone(), id).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .cancel_bounty(&a.other, &id);
}

// ---------------------------------------------------------------------------
// list_bounties: bounded ID range
// ---------------------------------------------------------------------------

#[test]
fn test_list_bounties_limit_capped_at_50() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &6000);

    for _ in 0..55 {
        post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 100);
    }

    let results = client.list_bounties(&None, &1, &100);
    assert_eq!(results.len(), 50); // clamped to 50
}

#[test]
fn test_list_bounties_bounded_range() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);

    for _ in 0..10 {
        post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 100);
    }

    // Only IDs 3..=5 should come back, regardless of how many bounties exist.
    let results = client.list_bounties(&None, &3, &3);
    assert_eq!(results.len(), 3);
    assert_eq!(results.get(0).unwrap().id, 3);
    assert_eq!(results.get(2).unwrap().id, 5);
}

#[test]
fn test_list_bounties_start_beyond_count_is_empty() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 100);

    assert_eq!(client.list_bounties(&None, &999, &10).len(), 0);
    assert_eq!(client.list_bounties(&None, &0, &10).len(), 0);
    assert_eq!(client.list_bounties(&None, &1, &0).len(), 0);
}

#[test]
fn test_list_bounties_status_filter_within_window() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);

    let id1 = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 100);
    let _id2 = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 100);
    client.cancel_bounty(&a.owner, &id1);

    let open_only = client.list_bounties(&Some(BountyStatus::Open), &1, &2);
    assert_eq!(open_only.len(), 1);
    assert_eq!(open_only.get(0).unwrap().id, 2);
}

// ---------------------------------------------------------------------------
// get_bounty / get_bounty_count
// ---------------------------------------------------------------------------

#[test]
#[should_panic(expected = "HostError: Error(Contract, #1)")] // BountyNotFound = 1
fn test_get_nonexistent_bounty() {
    let (_, client) = setup();
    client.get_bounty(&999);
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

#[test]
fn test_events() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &2000);

    // `env.events().all()` only returns events from the *last* contract
    // invocation (soroban-sdk 30 testutils), so each call is checked right
    // after it runs instead of accumulating a running total.
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    );

    client.claim_bounty(&a.claimant, &id);
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    );

    client.submit_work(&a.claimant, &id, &txt(&env, "link"));
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    );

    client.reject_work(&a.owner, &id, &txt(&env, "no"));
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    ); // "rejected" only (first rejection: no "disputed")

    client.submit_work(&a.claimant, &id, &txt(&env, "link2"));
    client.reject_work(&a.owner, &id, &txt(&env, "no again"));
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        2
    ); // "rejected" AND "disputed" (second rejection)

    client.approve_completion(&a.owner, &id);
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    ); // "completed"

    let id2 = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 100);
    client.cancel_bounty(&a.owner, &id2);
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    ); // "cancelled"
}

#[test]
fn test_resolve_dispute_emits_resolved_with_split_amounts() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);

    client.resolve_dispute(&a.arbiter, &id, &true);
    assert_eq!(
        env.events()
            .all()
            .filter_by_contract(&client.address)
            .events()
            .len(),
        1
    ); // "resolved" only, per the spec (approval/release emit "completed"; resolve/split emit "resolved")
}

// ---------------------------------------------------------------------------
// Balance conservation invariant across full lifecycles
// ---------------------------------------------------------------------------

#[test]
fn test_balance_conservation_invariant() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);

    let initial_mint: i128 = 50_000;
    token_admin.mint(&a.owner, &initial_mint);

    let get_total = || -> i128 {
        token.balance(&a.owner) + token.balance(&a.claimant) + token.balance(&client.address)
    };

    assert_eq!(get_total(), initial_mint);

    let amount: i128 = 10_000;
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, amount);
    assert_eq!(token.balance(&client.address), amount);
    assert_eq!(get_total(), initial_mint);

    client.claim_bounty(&a.claimant, &id);
    assert_eq!(get_total(), initial_mint);

    client.approve_completion(&a.owner, &id);
    assert_eq!(token.balance(&client.address), 0);
    assert_eq!(token.balance(&a.claimant), amount);
    assert_eq!(get_total(), initial_mint);
}

#[test]
fn test_balance_conservation_through_dispute_split() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);

    let initial_mint: i128 = 50_000;
    token_admin.mint(&a.owner, &initial_mint);
    let get_total = || -> i128 {
        token.balance(&a.owner) + token.balance(&a.claimant) + token.balance(&client.address)
    };

    let amount: i128 = 999;
    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, amount);
    let (_, _, _, dispute_ends) = drive_to_disputed(&env, &client, &a.owner, &a.claimant, id);
    assert_eq!(get_total(), initial_mint);

    set_ledger(&env, dispute_ends + 1);
    client.split_unresolved(&id);

    assert_eq!(token.balance(&client.address), 0);
    assert_eq!(get_total(), initial_mint);
}

// ---------------------------------------------------------------------------
// Full lifecycle smoke test
// ---------------------------------------------------------------------------

#[test]
fn test_full_happy_lifecycle() {
    let (env, client) = setup();
    let a = actors(&env);
    let (token, token_admin) = create_token(&env, &a.admin);
    token_admin.mint(&a.owner, &1000);

    let id = post_default(&env, &client, &a.owner, &a.arbiter, &token.address, 1000);
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Open);

    client.claim_bounty(&a.claimant, &id);
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Claimed);

    client.submit_work(&a.claimant, &id, &txt(&env, "https://example.com/pr"));
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Submitted);

    client.approve_completion(&a.owner, &id);
    assert_eq!(client.get_bounty(&id).status, BountyStatus::Completed);

    assert_eq!(token.balance(&a.claimant), 1000);
    assert_eq!(token.balance(&client.address), 0);
}
