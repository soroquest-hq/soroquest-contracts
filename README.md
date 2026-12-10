# SoroQuest Contracts

[![CI](https://github.com/soroquest-hq/soroquest-contracts/actions/workflows/ci.yml/badge.svg)](https://github.com/soroquest-hq/soroquest-contracts/actions/workflows/ci.yml)

The SoroQuest smart contract is an escrow system for managing bounties on the Stellar network. It holds USDC deposits securely until work is completed or the bounty is cancelled.

## Prerequisites

- Rust toolchain (`rustup`)
- `wasm32v1-none` target (`rustup target add wasm32v1-none`)
- Stellar CLI (`cargo install --locked stellar-cli --features opt`)

## Building and Testing

To build the contract into a WebAssembly binary:

```bash
stellar contract build
```

To run the full test suite:

```bash
cargo test
```

## Documentation

- [Architecture](docs/architecture.md): High-level design and storage layout.
- [Contract Reference](docs/contract-reference.md): Public functions and errors.

## Deployed Addresses

| Network | Address | Explorer |
|---------|---------|----------|
| Testnet | `CDAXXZPWBKY6JYW3UCKEPAJQEKTF6F52RHJWZGLWRLDVB2VCUPOSJMIR` | [Stellar Expert](https://stellar.expert/explorer/testnet/contract/CDAXXZPWBKY6JYW3UCKEPAJQEKTF6F52RHJWZGLWRLDVB2VCUPOSJMIR) |
| Mainnet | (Pending deployment) | [Stellar Expert](https://stellar.expert/explorer/public) |
