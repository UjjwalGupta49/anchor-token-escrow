import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { parseArgs } from "node:util";
import anchor from "@anchor-lang/core";
import { Connection, Keypair, PublicKey } from "@solana/web3.js";
import {
  createAssociatedTokenAccountIdempotent,
  createMint,
  getAssociatedTokenAddressSync,
  mintTo,
  TOKEN_2022_PROGRAM_ID,
  TOKEN_PROGRAM_ID,
} from "@solana/spl-token";
import type { AnchorTokenEscrow } from "../../target/types/anchor_token_escrow.js";

// @anchor-lang/core is CommonJS; BN and Wallet are only reachable from its default export under Node ESM.
const { AnchorProvider, BN, Program, Wallet } = anchor;

const IDL_PATH = new URL("../../target/idl/anchor_token_escrow.json", import.meta.url);
// Offer layout: 8-byte discriminator, then id: u64 (8 bytes), then maker: Pubkey.
const MAKER_OFFSET = 8 + 8;

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    url: { type: "string", default: "http://127.0.0.1:8899" },
    keypair: { type: "string", default: `${homedir()}/.config/solana/id.json` },
    "taker-keypair": { type: "string" },
    "token-program": { type: "string", default: "spl" },
    id: { type: "string" },
    "mint-a": { type: "string" },
    "mint-b": { type: "string" },
    "amount-a": { type: "string" },
    "amount-b": { type: "string" },
    "allowed-taker": { type: "string" },
    maker: { type: "string" },
    help: { type: "boolean", short: "h" },
  },
});

function loadKeypair(path: string): Keypair {
  return Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(path, "utf8"))));
}

function required(name: keyof typeof values): string {
  const value = values[name];
  if (typeof value !== "string") throw new Error(`--${name} is required`);
  return value;
}

const USAGE = `usage: pnpm escrow <command> [--flags]

commands:
  make-test-mints --taker-keypair <path> [--token-program spl|2022]
  make     --id <u64> --mint-a <pubkey> --mint-b <pubkey> --amount-a <u64> --amount-b <u64> [--allowed-taker <pubkey>]
  take     --maker <pubkey> --id <u64>
  refund   --id <u64>
  list     [--maker <pubkey>]

common flags:
  --url <rpc>        default http://127.0.0.1:8899
  --keypair <path>   default ~/.config/solana/id.json`;

const commands: Record<string, () => Promise<void>> = {
  "make-test-mints": makeTestMints,
  make,
  take,
  refund,
  list,
};

const command = commands[positionals[0] ?? ""];
if (values.help || !command) {
  console.log(USAGE);
  process.exit(values.help ? 0 : 1);
}

const connection = new Connection(values.url!, "confirmed");
const payer = loadKeypair(values.keypair!);
const provider = new AnchorProvider(connection, new Wallet(payer), { commitment: "confirmed" });
const idl = JSON.parse(readFileSync(IDL_PATH, "utf8")) as AnchorTokenEscrow;
const program = new Program<AnchorTokenEscrow>(idl, provider);

async function tokenProgramOf(mint: PublicKey): Promise<PublicKey> {
  const info = await connection.getAccountInfo(mint);
  if (!info) throw new Error(`mint ${mint.toBase58()} not found`);
  if (!info.owner.equals(TOKEN_PROGRAM_ID) && !info.owner.equals(TOKEN_2022_PROGRAM_ID)) {
    throw new Error(`${mint.toBase58()} is not owned by a token program`);
  }
  return info.owner;
}

function offerAddress(maker: PublicKey, id: InstanceType<typeof BN>): PublicKey {
  return PublicKey.findProgramAddressSync(
    [Buffer.from("offer"), maker.toBuffer(), id.toArrayLike(Buffer, "le", 8)],
    program.programId,
  )[0];
}

async function makeTestMints() {
  const taker = loadKeypair(required("taker-keypair"));
  const tokenProgram = values["token-program"] === "2022" ? TOKEN_2022_PROGRAM_ID : TOKEN_PROGRAM_ID;
  const mintA = await createMint(connection, payer, payer.publicKey, null, 6, undefined, undefined, tokenProgram);
  const mintB = await createMint(connection, payer, payer.publicKey, null, 6, undefined, undefined, tokenProgram);
  for (const [mint, owner] of [[mintA, payer.publicKey], [mintB, taker.publicKey]] as const) {
    const ata = await createAssociatedTokenAccountIdempotent(connection, payer, mint, owner, undefined, tokenProgram);
    await mintTo(connection, payer, mint, ata, payer, 1_000_000_000, [], undefined, tokenProgram);
  }
  console.log(`mint A ${mintA.toBase58()} (1000 tokens to ${payer.publicKey.toBase58()})`);
  console.log(`mint B ${mintB.toBase58()} (1000 tokens to ${taker.publicKey.toBase58()})`);
}

async function make() {
  const id = new BN(required("id"));
  const mintA = new PublicKey(required("mint-a"));
  const mintB = new PublicKey(required("mint-b"));
  const tokenProgram = await tokenProgramOf(mintA);
  const allowed = values["allowed-taker"] ? new PublicKey(values["allowed-taker"]) : null;
  const offer = offerAddress(payer.publicKey, id);
  const sig = await program.methods
    .makeOffer(id, new BN(required("amount-a")), new BN(required("amount-b")), allowed)
    .accountsPartial({
      maker: payer.publicKey,
      tokenMintA: mintA,
      tokenMintB: mintB,
      makerTokenAccountA: getAssociatedTokenAddressSync(mintA, payer.publicKey, false, tokenProgram),
      offer,
      vault: getAssociatedTokenAddressSync(mintA, offer, true, tokenProgram),
      tokenProgram,
    })
    .rpc();
  console.log(`offer ${offer.toBase58()}\ntx ${sig}`);
}

async function take() {
  const maker = new PublicKey(required("maker"));
  const offer = offerAddress(maker, new BN(required("id")));
  const state = await program.account.offer.fetch(offer);
  const mintA = state.tokenMintA;
  const mintB = state.tokenMintB;
  const tokenProgram = await tokenProgramOf(mintA);
  const ata = (mint: PublicKey, owner: PublicKey) =>
    getAssociatedTokenAddressSync(mint, owner, true, tokenProgram);
  const sig = await program.methods
    .takeOffer()
    .accountsPartial({
      taker: payer.publicKey,
      maker,
      tokenMintA: mintA,
      tokenMintB: mintB,
      takerTokenAccountA: ata(mintA, payer.publicKey),
      takerTokenAccountB: ata(mintB, payer.publicKey),
      makerTokenAccountB: ata(mintB, maker),
      offer,
      vault: ata(mintA, offer),
      tokenProgram,
    })
    .rpc();
  console.log(`tx ${sig}`);
}

async function refund() {
  const offer = offerAddress(payer.publicKey, new BN(required("id")));
  const state = await program.account.offer.fetch(offer);
  const mintA = state.tokenMintA;
  const tokenProgram = await tokenProgramOf(mintA);
  const sig = await program.methods
    .refundOffer()
    .accountsPartial({
      maker: payer.publicKey,
      tokenMintA: mintA,
      makerTokenAccountA: getAssociatedTokenAddressSync(mintA, payer.publicKey, false, tokenProgram),
      offer,
      vault: getAssociatedTokenAddressSync(mintA, offer, true, tokenProgram),
      tokenProgram,
    })
    .rpc();
  console.log(`tx ${sig}`);
}

async function list() {
  const maker = values.maker ? new PublicKey(values.maker) : payer.publicKey;
  const offers = await program.account.offer.all([
    { memcmp: { offset: MAKER_OFFSET, bytes: maker.toBase58() } },
  ]);
  for (const { publicKey, account } of offers) {
    const taker = account.allowedTaker?.toBase58() ?? "anyone";
    console.log(
      `${publicKey.toBase58()} id=${account.id} A=${account.tokenMintA} B=${account.tokenMintB} ` +
        `wants=${account.tokenBWantedAmount} taker=${taker}`,
    );
  }
  if (offers.length === 0) console.log(`no open offers for ${maker.toBase58()}`);
}

await command();
