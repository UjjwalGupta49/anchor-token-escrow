Built December 2026.

# anchor-token-escrow

A two-party token swap on Solana, written with Anchor. It works with SPL Token mints and Token-2022 mints.

## What it does

- A maker locks some of token A in a vault and says how much token B they want back.
- Any taker who pays that much token B gets the token A in the same transaction. Neither side has to trust the other.
- The maker can make an offer private, so only one named wallet can take it.
- The maker can cancel an open offer and get their token A back.

## Credits

This repo is adapted from the `tokens/escrow/anchor` example in Solana Foundation's program-examples:

- Source: https://github.com/solana-foundation/program-examples/tree/main/tokens/escrow/anchor
- Commit used: `b8eec21190a91a652921e6b2a74c321151852044`
- Licence: MIT, Copyright (c) 2026 Solana Foundation

That example says it is based on Dean Little's Anchor Escrow (https://github.com/deanmlittle/anchor-escrow-2024). Dean Little's repo has no licence, so nothing was copied from it. All adapted code comes from the program-examples version.

## What changed

- Real custom errors: `ZeroAmount`, `SameMint` and `TakerNotAllowed`. The upstream `error.rs` only has a placeholder.
- Private offers. `Offer` has a new field, `allowed_taker: Option<Pubkey>`. If it is set, only that wallet can take the offer.
- Both amounts must be above zero, and token A and token B must be different mints.
- The code that empties and closes the vault is in one helper, `release_vault`. Upstream has two copies of it, in take and in refund.
- The transfer helper takes signer seeds, so it handles both normal transfers and transfers signed by the offer PDA.
- Every test runs twice: once with SPL Token mints and once with Token-2022 mints. Upstream tests Token-2022 only.
- More failure tests: too little token B, taking the same offer twice, wrong mint B, zero amounts, same mint, and a private offer taken by a stranger. Each one checks the exact error code.
- A TypeScript CLI that can make, take, refund and list offers.
- Anchor 1.2.2 and litesvm 0.15.2. Upstream uses Anchor 1.2.1 and litesvm 0.18.1. See "Build and test" for why litesvm is older.
- Renamed the crate from `escrow` to `anchor_token_escrow` and the handlers to `handle_*`. Removed `constants.rs`; the offer space is `Offer::DISCRIMINATOR.len() + Offer::INIT_SPACE`.

## Flow

```
make_offer
  maker ATA (token A) --- amount A ---> vault
                                         (ATA of token A, owned by the offer PDA)

take_offer
  taker ATA (token B) --- amount B ---> maker ATA (token B)
  vault --------------- all of A -----> taker ATA (token A)   signed by the offer PDA
  vault and offer are closed; their rent goes back to the maker

refund_offer
  vault --------------- all of A -----> maker ATA (token A)   signed by the offer PDA
  vault and offer are closed; their rent goes back to the maker
```

The offer PDA has seeds `["offer", maker, id]`. `id` is a `u64` the maker picks, so one maker can have many open offers.

## Accounts

| Account | Used in | Why it is there |
|---|---|---|
| `maker` | all three | Signs and pays to create the offer. Gets the rent back when the offer closes. In `take_offer` it is not a signer; it is checked against `offer.maker`. |
| `taker` | take | Signs, pays token B, and pays for any token accounts that need creating. |
| `token_mint_a`, `token_mint_b` | make, take (refund uses A only) | `transfer_checked` needs the mint to read decimals. They also tie the token accounts and the offer to the right tokens. |
| `maker_token_account_a` | make, refund | Where token A comes from, and where a refund sends it. |
| `taker_token_account_a` | take | Where the taker receives token A. Created if missing. |
| `taker_token_account_b` | take | Where the taker's token B comes from. |
| `maker_token_account_b` | take | Where the maker receives token B. Created if missing, paid by the taker. |
| `offer` | all three | A PDA that stores the terms: maker, both mints, amount of B wanted, the bump, and the optional allowed taker. It also owns the vault, so only this program can move the vault's tokens. |
| `vault` | all three | An associated token account for token A, owned by the offer PDA. It holds token A while the offer is open. |
| `token_program` | all three | SPL Token or Token-2022. The mints must belong to it. |
| `associated_token_program` | make, take | Creates the vault and any missing token accounts. |
| `system_program` | make, take | Creates the offer account and pays rent. |

The offer stores its bump when it is created. Later instructions check the PDA with that stored bump instead of searching for it again.

## SPL Token and Token-2022

- Token accounts and mints are typed as `InterfaceAccount<Mint>` and `InterfaceAccount<TokenAccount>`. The program is typed as `Interface<TokenInterface>`. These accept accounts owned by either token program. `Program<Token>` would accept only SPL Token.
- `mint::token_program = token_program` on the mints makes sure the mint really belongs to the token program the caller passed.
- Transfers use `transfer_checked` instead of `transfer`. It also takes the mint and its decimals, and the token program rejects the transfer if they do not match. Token-2022 also needs the mint account for its extensions, and plain `transfer` does not pass it.
- This program does not handle Token-2022 extensions such as transfer fees or transfer hooks. Mints with those extensions may fail or behave differently. That is out of scope.

## Build and test

Versions used:

- Anchor CLI 1.2.2 (`anchor-lang` and `anchor-spl` 1.2.2)
- Solana CLI 4.1.2 (Agave), `cargo-build-sbf` 4.1.0
- Rust 1.89.0 for host tests, pinned by `rust-toolchain.toml`
- litesvm 0.15.2
- Node 22.23.2, pnpm 12.6.0, `@anchor-lang/core` 1.2.2, `@solana/web3.js` 1.99.0, `@solana/spl-token` 0.4.15

```bash
anchor build
cargo test
```

The tests use LiteSVM. They load the built program from `target/deploy/anchor_token_escrow.so`, so run `anchor build` first.

On a fresh clone, `anchor build` creates a new deploy keypair in `target/deploy/` (keypairs are not committed). It then prints `Program ID mismatch detected` and still exits 0. The tests use the id in `declare_id!`, so they pass anyway. If you want to deploy under your own id, run `anchor keys sync` and rebuild.

Output from a fresh clone:

```
test spl_token::refund_by_non_maker_fails ... ok
test spl_token::make_offer_moves_tokens_into_vault ... ok
test spl_token::same_mint_fails ... ok
test spl_token::zero_amounts_fail ... ok
test spl_token::refund_returns_tokens_to_maker ... ok
test spl_token::wrong_mint_b_fails ... ok
test spl_token::private_offer_rejects_stranger ... ok
test spl_token::take_offer_swaps_tokens_and_closes_accounts ... ok
test spl_token::take_with_too_little_b_fails ... ok
test spl_token::double_take_fails ... ok
test token_2022::private_offer_rejects_stranger ... ok
test token_2022::make_offer_moves_tokens_into_vault ... ok
test token_2022::same_mint_fails ... ok
test token_2022::refund_by_non_maker_fails ... ok
test token_2022::double_take_fails ... ok
test token_2022::refund_returns_tokens_to_maker ... ok
test token_2022::take_offer_swaps_tokens_and_closes_accounts ... ok
test token_2022::take_with_too_little_b_fails ... ok
test token_2022::wrong_mint_b_fails ... ok
test token_2022::zero_amounts_fail ... ok
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s
```

Each case runs once with SPL Token mints and once with Token-2022 mints. The failure tests check the exact error, and the same error came back under both token programs:

| Case | What happens | Error |
|---|---|---|
| `refund_by_non_maker_fails` | Bob passes himself as `maker` for Alice's offer | 2006 `ConstraintSeeds` |
| `take_with_too_little_b_fails` | The taker holds 49.999999 B, the offer wants 50 | token program error 1 (insufficient funds) |
| `double_take_fails` | The same take is sent again after the offer closed | 3012 `AccountNotInitialized` |
| `wrong_mint_b_fails` | The taker passes a different mint as `token_mint_b` | 2001 `ConstraintHasOne` |
| `zero_amounts_fail` | `a = 0`, then `b = 0` | 6000 `ZeroAmount` |
| `same_mint_fails` | `token_mint_b` is mint A | 6001 `SameMint` |
| `private_offer_rejects_stranger` | Someone other than `allowed_taker` takes | 6002 `TakerNotAllowed` |

litesvm is on 0.15.2, not the 0.18.x that upstream uses. litesvm 0.16 and later pull in Agave crates that need a newer Rust than the 1.89.0 that `anchor init` pins. 0.15.2 is the newest that builds with 1.89.0.

## CLI demo against a local validator

The CLI is in `cli/`. It reads the IDL from `target/idl/anchor_token_escrow.json` and the types from `target/types/`, so run `anchor build` first.

```bash
solana-test-validator --reset --ledger test-ledger \
  --bpf-program 4Jw62dYvhkbkJoTm63RXwYNywcPuSU6DfQaoTTxrHdWp target/deploy/anchor_token_escrow.so

cd cli && pnpm install
# throwaway keys, kept outside the repo
for k in maker taker stranger; do
  solana-keygen new -o /tmp/escrow-$k.json --no-bip39-passphrase
  solana airdrop 10 $(solana-keygen pubkey /tmp/escrow-$k.json) --url localhost
done
```

Every command takes `--url` (default `http://127.0.0.1:8899`) and `--keypair` (default `~/.config/solana/id.json`). Amounts are in base units. The test mints use 6 decimals, so `100000000` is 100 tokens. The CLI finds each mint's token program from the mint account's owner. `make-test-mints --token-program spl|2022` picks which program the test mints use.

`list` finds offers with `getProgramAccounts` and a filter on the `maker` field. That field starts at byte 16: 8 bytes of Anchor discriminator, then the 8-byte `id`.

Real run with Token-2022 mints. Keypair paths are shortened to `maker.json` and so on, and transaction signatures are cut:

```
$ pnpm escrow make-test-mints --keypair maker.json --taker-keypair taker.json --token-program 2022
mint A 8XTwNw2xqN8u6HarjAhNTFDXjv6XBug2K6whPm5pwUJB (1000 tokens to CUMHKMVKNxnrdBHt39o9NStsuD8xGnmZ2CTVMvnfd3an)
mint B 5KwBMkw2i4cTPMruqovTfjQeAYGeDG29DP9uvkWpQcdc (1000 tokens to gh6tQCmYkNK5XTyA4SLvW5ViWPHpKAfAv4coTe6g2Xx)
$ pnpm escrow make --keypair maker.json --id 20 --mint-a 8XTw...wUJB --mint-b 5KwB...Qcdc --amount-a 100000000 --amount-b 50000000
offer BpNQ2vK9RANimZJQwxQqUbAJCLbtVLCHCCyyiEZHQ8hj
$ pnpm escrow list --keypair maker.json
BpNQ2vK9RANimZJQwxQqUbAJCLbtVLCHCCyyiEZHQ8hj id=20 A=8XTw...wUJB B=5KwB...Qcdc wants=50000000 taker=anyone
before take: maker A=900 B=0 | taker A=0 B=1000
$ pnpm escrow take --keypair taker.json --maker CUMHKMVKNxnrdBHt39o9NStsuD8xGnmZ2CTVMvnfd3an --id 20
after take:  maker A=900 B=50 | taker A=100 B=950
$ pnpm escrow list --keypair maker.json
no open offers for CUMHKMVKNxnrdBHt39o9NStsuD8xGnmZ2CTVMvnfd3an
$ pnpm escrow make --keypair maker.json --id 21 ...      # then refund it
before refund: maker A=800
$ pnpm escrow refund --keypair maker.json --id 21
after refund:  maker A=900
$ pnpm escrow make --keypair maker.json --id 22 ... --allowed-taker gh6tQCmYkNK5XTyA4SLvW5ViWPHpKAfAv4coTe6g2Xx
$ pnpm escrow take --keypair stranger.json --maker CUMHKMVKNxnrdBHt39o9NStsuD8xGnmZ2CTVMvnfd3an --id 22
AnchorError: AnchorError thrown in programs/anchor-token-escrow/src/instructions/take_offer.rs:74. Error Code: TakerNotAllowed. Error Number: 6002. Error Message: This offer is reserved for a different taker.
$ pnpm escrow take --keypair taker.json --maker CUMHKMVKNxnrdBHt39o9NStsuD8xGnmZ2CTVMvnfd3an --id 22
after private take: taker A=200
```

The balance lines come from `spl-token balance`. The same run with SPL Token mints (`--token-program spl`, mint owner `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA`) gave the same balances and the same `TakerNotAllowed` error. The stranger was given some token B first. Without a token B account, the take fails earlier with 3012 `AccountNotInitialized` on `taker_token_account_b`.

## Disclaimer

Learning project. Unaudited. Not for production.

## License

MIT. See `LICENSE`.

Copyright (c) 2026 Ujjwal Gupta.
Parts adapted from program-examples are Copyright (c) 2026 Solana Foundation.
