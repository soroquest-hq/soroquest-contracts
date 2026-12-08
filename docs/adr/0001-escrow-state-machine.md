# ADR 0001: Escrow State Machine and Lifecycle Transitions

## Status

Accepted (superseded in part by Phase 3; this revision documents the
current 6-state machine)

## Context

A decentralized bounty escrow contract must mediate financial transactions
between untrusted bounty creators (funders) and arbitrary contributors
without introducing custodial risk, fund locking, or race conditions.

Existing Web3 bounty systems often suffer from two failure modes:

1. Contributors submit work, but the funder goes unresponsive, indefinitely
   locking the contributor out of compensation.
2. A funder locks tokens, a malicious actor immediately claims the bounty
   with no intention of doing the work, locking the funder's capital
   indefinitely.

The original (Phase 1/2) 4-state machine addressed failure mode 2 via
`claim_deadline`, but had no submission or review step at all: an owner
could simply never call `approve_completion`, leaving failure mode 1
completely unaddressed. Phase 3 closes that gap.

## Decision

The contract implements a deterministic 6-state machine:

- `Open` — Initial state upon creation with locked tokens.
- `Claimed` — A contributor has claimed exclusive intent, with a
  ledger-based `claim_deadline` by which they must submit work.
- `Submitted` — The claimant has submitted work; the owner has
  `review_window` ledgers to approve or reject it.
- `Disputed` — The owner has rejected a submission twice; the arbiter has
  `review_window` ledgers to resolve it.
- `Completed` — Funds have been released to the claimant (in full, or
  split with the owner).
- `Cancelled` — Funds have been returned to the owner (in full).

### Transitions

- `post_bounty`: — → `Open`. Requires `arbiter != owner`, a future
  `claim_deadline` capped at ~60 days, and a `review_window` between 60
  ledgers and ~30 days.
- `claim_bounty`: `Open` → `Claimed`, only by `claim_deadline`, only by an
  address that is neither the owner nor the arbiter.
- `submit_work`: `Claimed` → `Submitted`, only by the claimant, only by
  `claim_deadline`. Sets `review_ends = ledger + review_window`.
- `approve_completion`: `Claimed` / `Submitted` / `Disputed` → `Completed`,
  only by the owner. Pays the claimant in full.
- `reject_work`: `Submitted` → `Claimed` or `Disputed`, only by the owner,
  only by `review_ends`, with a required reason.
  - First rejection → `Claimed`, extending `claim_deadline` to the later of
    its current value and `ledger + review_window` (so the claimant always
    gets at least a full review window to resubmit).
  - Second rejection → `Disputed`, setting
    `dispute_ends = ledger + review_window`.
- `release_after_review`: `Submitted` → `Completed`, **permissionless**,
  only once `ledger > review_ends`. This is the direct fix for failure mode
  1: if the owner goes silent after a submission, anyone (typically the
  claimant themselves, or an automated keeper) can release the funds once
  the review window lapses.
- `resolve_dispute`: `Disputed` → `Completed` or `Cancelled`, only by the
  arbiter, only by `dispute_ends`. Pays the full amount to whichever side
  the arbiter judges correct.
- `split_unresolved`: `Disputed` → `Completed`, **permissionless**, only
  once `ledger > dispute_ends`. If the arbiter also goes silent, this
  splits the amount evenly (any odd unit to the claimant) rather than
  locking funds indefinitely.
- `cancel_bounty`: `Open` → `Cancelled` at any time; `Claimed` → `Cancelled`
  only once `ledger > claim_deadline`. **Never** from `Submitted` or
  `Disputed` — once work is submitted, the bounty's fate runs through
  approval, rejection, dispute resolution, or the permissionless escape
  hatches above, never cancellation.

### Why every state has an exit that doesn't require a silent party

- **Owner goes silent after submission:** `release_after_review` (anyone,
  after `review_ends`).
- **Owner goes silent while `Open`/`Claimed`-past-deadline:** the owner is
  the only party with funds at stake here, so there is no one else to
  protect; `cancel_bounty` remains available to them whenever they do act.
- **Claimant goes silent after claiming:** `cancel_bounty` once
  `claim_deadline` passes.
- **Arbiter goes silent during a dispute:** `split_unresolved` (anyone,
  after `dispute_ends`).

`post_bounty`'s caps on `claim_deadline` and `review_window` exist
specifically so that the worst-case chain of events above is bounded in
ledger terms — see ADR 0003 for how that bound relates to storage TTL.

## Consequences

- State transitions are deterministic; `Completed` and `Cancelled` are
  terminal.
- The arbiter is a **trusted party**: `resolve_dispute` does not verify its
  judgment, only that the correct address is calling it within the dispute
  window. See `docs/contract-reference.md`.
- Two permissionless functions (`release_after_review`,
  `split_unresolved`) exist purely as deadlines for parties who might go
  silent; neither requires `require_auth()`.
