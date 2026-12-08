# ADR 0003: Soroban State Storage Tier and TTL Strategy

## Status

Accepted (revised in Phase 3: corrects the storage tier used for the
bounty counter, the TTL value and its justification, and adds instance-TTL
extension)

## Context

Soroban introduces a state archival mechanism where contract state is
partitioned into three tiers:

- **Temporary Storage**: Ephemeral data evicted when TTL expires; cannot
  be restored.
- **Instance Storage**: Bound to the contract executable itself (its code
  and any instance-level data), shared across contract invocations.
- **Persistent Storage**: Retained across ledgers, can be archived and
  restored, suitable for core user assets and balances.

Every persistent (and instance) entry has its own TTL, measured in
ledgers; once it elapses, the entry is archived and must be restored
(at a cost) before it can be read or written again. The network enforces a
maximum TTL extension per `extend_ttl` call — this is a network setting,
not a contract constant, and can change between protocol upgrades.

### Correction (Phase 3)

Phase 1/2's version of this ADR stated that `BountyCount` is stored in
`Instance` storage. That was never true: `storage.rs` has always stored it
under `StorageKey::BountyCount` in `Persistent` storage, alongside every
`Bounty` record. This revision corrects that.

### Correction (Phase 3)

The TTL constant's comment claimed `535,000` ledgers was "~1 year on
Stellar mainnet." At ~5 seconds per ledger, `535,000` ledgers is
`535,000 * 5 / 86,400 ≈ 31` days — about a month, not a year. This
revision fixes both the comment and the value (see below).

## Decision

1. **Bounty counter and bounty records**: Both `StorageKey::BountyCount`
   and `StorageKey::Bounty(u64)` are stored in `Persistent` storage. Using
   persistent storage (rather than temporary) guarantees that escrow
   records cannot be silently evicted; archived entries can always be
   restored via Soroban's restore-footprint operation.
2. **Contract instance TTL**: Every write (`increment_bounty_count`,
   `save_bounty`) also calls `env.storage().instance().extend_ttl(...)`.
   Instance storage (hosting the contract's own executable and metadata)
   has a TTL independent of any individual bounty's persistent entry; if
   it is allowed to lapse, the whole contract becomes unreachable until
   restored, regardless of any single bounty's own TTL. Earlier phases
   never extended it at all.
3. **TTL extension size**: `LEDGER_TTL_EXTENSION = 3,110,400` ledgers
   (~180 days at today's ~5s ledger close time). This is the documented
   Mainnet maximum TTL extension per call as of Protocol 29 (checked
   2026-10-22, via the
   [storage-strategies guide](https://developers.stellar.org/docs/build/guides/storage/storage-strategies)).
   Because it is a network setting, verify it with
   `stellar network settings --network <net>` before deploying to a
   network whose actual maximum might differ, and lower the constant if
   so.

   This value is not arbitrary: it is sized to exactly cover the longest
   lifecycle a bounty can have under the Phase 3 rules (see ADR 0001) —
   a `claim_deadline` capped at ~60 days, followed by up to four ~30-day
   review/dispute windows (the first review, the resubmission window after
   a first rejection, the second review, and the dispute window after a
   second rejection): `60 + 4 * 30 = 180` days. Every write re-extends the
   TTL from the ledger it happens on, and the gap between any two writes
   along that path (at most ~60 days) is far smaller than 180 days, so a
   live bounty cannot be archived during its longest possible lifecycle.
   See `storage.rs` for the full derivation in code.
4. **Data size minimization**: `Bounty` structs store only the fields each
   function actually needs (identifiers, state enums, amounts, bounded
   strings), keeping ledger footprint and fees low.

## Consequences

- Cost-effective storage scaling with bounty volume (`list_bounties` reads
  a bounded ID range rather than the whole history — see
  `docs/contract-reference.md`).
- Safe archival resilience for escrows of any duration up to the
  documented network maximum; a bounty whose owner, claimant and arbiter
  all go silent *after* its defined lifecycle ends (e.g., nobody ever
  calls `split_unresolved`) can still eventually have its persistent entry
  archived, like any other long-idle Soroban storage — this is a general
  property of TTL-based storage, not something Phase 3 introduces or can
  fully eliminate, since both escape-hatch functions are intentionally
  permissionless rather than deadline-bound to a single additional caller.
