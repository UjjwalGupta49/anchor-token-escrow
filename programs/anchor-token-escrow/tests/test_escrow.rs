use {
    anchor_lang::{
        solana_program::{
            instruction::Instruction, program_pack::Pack, pubkey::Pubkey, system_instruction,
            system_program,
        },
        AccountDeserialize, InstructionData, ToAccountMetas,
    },
    anchor_spl::{
        associated_token::{
            get_associated_token_address_with_program_id,
            spl_associated_token_account::instruction::create_associated_token_account_idempotent,
            ID as ASSOCIATED_TOKEN_PROGRAM_ID,
        },
        token_2022::spl_token_2022,
        token_interface::TokenAccount,
    },
    anchor_token_escrow::Offer,
    litesvm::LiteSVM,
    solana_instruction_error::InstructionError,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
    solana_transaction_error::TransactionError,
};

const INITIAL_BALANCE: u64 = 1_000_000_000;
const A_OFFERED: u64 = 100_000_000;
const B_WANTED: u64 = 50_000_000;

const ZERO_AMOUNT: u32 = 6000;
const SAME_MINT: u32 = 6001;
const TAKER_NOT_ALLOWED: u32 = 6002;
const CONSTRAINT_HAS_ONE: u32 = 2001;
const CONSTRAINT_SEEDS: u32 = 2006;
const ACCOUNT_NOT_INITIALIZED: u32 = 3012;
const TOKEN_INSUFFICIENT_FUNDS: u32 = 1;

struct Env {
    svm: LiteSVM,
    token_program: Pubkey,
    alice: Keypair,
    bob: Keypair,
    mint_a: Pubkey,
    mint_b: Pubkey,
}

impl Env {
    fn new(token_program: Pubkey) -> Self {
        let mut svm = LiteSVM::new();
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/deploy/anchor_token_escrow.so"
        ));
        svm.add_program(anchor_token_escrow::id(), bytes).unwrap();
        let alice = Keypair::new();
        let bob = Keypair::new();
        svm.airdrop(&alice.pubkey(), 10_000_000_000).unwrap();
        svm.airdrop(&bob.pubkey(), 10_000_000_000).unwrap();
        let mut env = Env {
            svm,
            token_program,
            alice,
            bob,
            mint_a: Pubkey::default(),
            mint_b: Pubkey::default(),
        };
        env.mint_a = env.create_mint(&env.alice.insecure_clone(), INITIAL_BALANCE);
        env.mint_b = env.create_mint(&env.bob.insecure_clone(), INITIAL_BALANCE);
        env
    }

    fn ata(&self, owner: &Pubkey, mint: &Pubkey) -> Pubkey {
        get_associated_token_address_with_program_id(owner, mint, &self.token_program)
    }

    fn send(&mut self, ixs: &[Instruction], signers: &[&Keypair]) -> Result<(), TransactionError> {
        let msg = Message::new_with_blockhash(
            ixs,
            Some(&signers[0].pubkey()),
            &self.svm.latest_blockhash(),
        );
        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers).unwrap();
        self.svm.send_transaction(tx).map(|_| ()).map_err(|e| e.err)
    }

    fn create_mint(&mut self, authority: &Keypair, amount: u64) -> Pubkey {
        let mint = Keypair::new();
        let space = spl_token_2022::state::Mint::LEN;
        let holder = self.ata(&authority.pubkey(), &mint.pubkey());
        let ixs = [
            system_instruction::create_account(
                &authority.pubkey(),
                &mint.pubkey(),
                self.svm.minimum_balance_for_rent_exemption(space),
                space as u64,
                &self.token_program,
            ),
            spl_token_2022::instruction::initialize_mint2(
                &self.token_program,
                &mint.pubkey(),
                &authority.pubkey(),
                None,
                6,
            )
            .unwrap(),
            create_associated_token_account_idempotent(
                &authority.pubkey(),
                &authority.pubkey(),
                &mint.pubkey(),
                &self.token_program,
            ),
            spl_token_2022::instruction::mint_to(
                &self.token_program,
                &mint.pubkey(),
                &holder,
                &authority.pubkey(),
                &[],
                amount,
            )
            .unwrap(),
        ];
        self.send(&ixs, &[authority, &mint]).unwrap();
        mint.pubkey()
    }

    fn balance(&self, address: &Pubkey) -> u64 {
        let account = self.svm.get_account(address).unwrap();
        TokenAccount::try_deserialize(&mut account.data.as_slice())
            .unwrap()
            .amount
    }

    fn is_closed(&self, address: &Pubkey) -> bool {
        self.svm
            .get_account(address)
            .is_none_or(|a| a.lamports == 0)
    }

    fn offer_address(maker: &Pubkey, id: u64) -> Pubkey {
        Pubkey::find_program_address(
            &[b"offer", maker.as_ref(), &id.to_le_bytes()],
            &anchor_token_escrow::id(),
        )
        .0
    }

    fn make_offer_ix(
        &self,
        id: u64,
        a: u64,
        b: u64,
        mint_b: Pubkey,
        allowed_taker: Option<Pubkey>,
    ) -> Instruction {
        let maker = self.alice.pubkey();
        let offer = Self::offer_address(&maker, id);
        Instruction::new_with_bytes(
            anchor_token_escrow::id(),
            &anchor_token_escrow::instruction::MakeOffer {
                id,
                token_a_offered_amount: a,
                token_b_wanted_amount: b,
                allowed_taker,
            }
            .data(),
            anchor_token_escrow::accounts::MakeOffer {
                maker,
                token_mint_a: self.mint_a,
                token_mint_b: mint_b,
                maker_token_account_a: self.ata(&maker, &self.mint_a),
                offer,
                vault: self.ata(&offer, &self.mint_a),
                associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
                token_program: self.token_program,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    fn make_offer(&mut self, id: u64, allowed_taker: Option<Pubkey>) -> Pubkey {
        let ix = self.make_offer_ix(id, A_OFFERED, B_WANTED, self.mint_b, allowed_taker);
        let alice = self.alice.insecure_clone();
        self.send(&[ix], &[&alice]).unwrap();
        Self::offer_address(&alice.pubkey(), id)
    }

    fn take_offer_ix(&self, taker: &Pubkey, offer: Pubkey, mint_b: Pubkey) -> Instruction {
        let maker = self.alice.pubkey();
        Instruction::new_with_bytes(
            anchor_token_escrow::id(),
            &anchor_token_escrow::instruction::TakeOffer {}.data(),
            anchor_token_escrow::accounts::TakeOffer {
                taker: *taker,
                maker,
                token_mint_a: self.mint_a,
                token_mint_b: mint_b,
                taker_token_account_a: self.ata(taker, &self.mint_a),
                taker_token_account_b: self.ata(taker, &mint_b),
                maker_token_account_b: self.ata(&maker, &mint_b),
                offer,
                vault: self.ata(&offer, &self.mint_a),
                associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
                token_program: self.token_program,
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    fn refund_offer_ix(&self, maker: Pubkey, offer: Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            anchor_token_escrow::id(),
            &anchor_token_escrow::instruction::RefundOffer {}.data(),
            anchor_token_escrow::accounts::RefundOffer {
                maker,
                token_mint_a: self.mint_a,
                maker_token_account_a: self.ata(&maker, &self.mint_a),
                offer,
                vault: self.ata(&offer, &self.mint_a),
                token_program: self.token_program,
            }
            .to_account_metas(None),
        )
    }
}

fn assert_custom_error(result: Result<(), TransactionError>, code: u32) {
    assert_eq!(
        result,
        Err(TransactionError::InstructionError(
            0,
            InstructionError::Custom(code)
        ))
    );
}

fn make_offer_moves_tokens_into_vault(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let maker = env.alice.pubkey();

    assert_eq!(env.balance(&env.ata(&offer, &env.mint_a)), A_OFFERED);
    assert_eq!(
        env.balance(&env.ata(&maker, &env.mint_a)),
        INITIAL_BALANCE - A_OFFERED
    );
    let account = env.svm.get_account(&offer).unwrap();
    let state = Offer::try_deserialize(&mut account.data.as_slice()).unwrap();
    assert_eq!(state.maker, maker);
    assert_eq!(state.token_mint_a, env.mint_a);
    assert_eq!(state.token_mint_b, env.mint_b);
    assert_eq!(state.token_b_wanted_amount, B_WANTED);
    assert_eq!(state.allowed_taker, None);
}

fn take_offer_swaps_tokens_and_closes_accounts(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let (maker, taker) = (env.alice.pubkey(), env.bob.pubkey());
    let ix = env.take_offer_ix(&taker, offer, env.mint_b);
    let bob = env.bob.insecure_clone();
    env.send(&[ix], &[&bob]).unwrap();

    assert_eq!(env.balance(&env.ata(&taker, &env.mint_a)), A_OFFERED);
    assert_eq!(
        env.balance(&env.ata(&taker, &env.mint_b)),
        INITIAL_BALANCE - B_WANTED
    );
    assert_eq!(env.balance(&env.ata(&maker, &env.mint_b)), B_WANTED);
    assert!(env.is_closed(&offer));
    assert!(env.is_closed(&env.ata(&offer, &env.mint_a)));
}

fn refund_returns_tokens_to_maker(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let maker = env.alice.pubkey();
    let ix = env.refund_offer_ix(maker, offer);
    let alice = env.alice.insecure_clone();
    env.send(&[ix], &[&alice]).unwrap();

    assert_eq!(env.balance(&env.ata(&maker, &env.mint_a)), INITIAL_BALANCE);
    assert!(env.is_closed(&offer));
    assert!(env.is_closed(&env.ata(&offer, &env.mint_a)));
}

fn refund_by_non_maker_fails(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let bob = env.bob.insecure_clone();
    let create_ata = create_associated_token_account_idempotent(
        &bob.pubkey(),
        &bob.pubkey(),
        &env.mint_a,
        &token_program,
    );
    env.send(&[create_ata], &[&bob]).unwrap();

    let ix = env.refund_offer_ix(bob.pubkey(), offer);
    assert_custom_error(env.send(&[ix], &[&bob]), CONSTRAINT_SEEDS);
    assert_eq!(env.balance(&env.ata(&offer, &env.mint_a)), A_OFFERED);
}

fn take_with_too_little_b_fails(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let carol = Keypair::new();
    env.svm.airdrop(&carol.pubkey(), 10_000_000_000).unwrap();
    let carol_b = env.ata(&carol.pubkey(), &env.mint_b);
    let bob = env.bob.insecure_clone();
    let fund_carol = [
        create_associated_token_account_idempotent(
            &bob.pubkey(),
            &carol.pubkey(),
            &env.mint_b,
            &token_program,
        ),
        spl_token_2022::instruction::mint_to(
            &token_program,
            &env.mint_b,
            &carol_b,
            &bob.pubkey(),
            &[],
            B_WANTED - 1,
        )
        .unwrap(),
    ];
    env.send(&fund_carol, &[&bob]).unwrap();

    let ix = env.take_offer_ix(&carol.pubkey(), offer, env.mint_b);
    assert_custom_error(env.send(&[ix], &[&carol]), TOKEN_INSUFFICIENT_FUNDS);
    assert_eq!(env.balance(&env.ata(&offer, &env.mint_a)), A_OFFERED);
}

fn double_take_fails(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let bob = env.bob.insecure_clone();
    let ix = env.take_offer_ix(&bob.pubkey(), offer, env.mint_b);
    env.send(std::slice::from_ref(&ix), &[&bob]).unwrap();
    env.svm.expire_blockhash();

    assert_custom_error(env.send(&[ix], &[&bob]), ACCOUNT_NOT_INITIALIZED);
}

fn wrong_mint_b_fails(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let offer = env.make_offer(1, None);
    let bob = env.bob.insecure_clone();
    let mint_c = env.create_mint(&bob, INITIAL_BALANCE);

    let ix = env.take_offer_ix(&bob.pubkey(), offer, mint_c);
    assert_custom_error(env.send(&[ix], &[&bob]), CONSTRAINT_HAS_ONE);
}

fn zero_amounts_fail(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let alice = env.alice.insecure_clone();
    let zero_a = env.make_offer_ix(1, 0, B_WANTED, env.mint_b, None);
    assert_custom_error(env.send(&[zero_a], &[&alice]), ZERO_AMOUNT);
    let zero_b = env.make_offer_ix(2, A_OFFERED, 0, env.mint_b, None);
    assert_custom_error(env.send(&[zero_b], &[&alice]), ZERO_AMOUNT);
}

fn same_mint_fails(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let alice = env.alice.insecure_clone();
    let ix = env.make_offer_ix(1, A_OFFERED, B_WANTED, env.mint_a, None);
    assert_custom_error(env.send(&[ix], &[&alice]), SAME_MINT);
}

fn private_offer_rejects_stranger(token_program: Pubkey) {
    let mut env = Env::new(token_program);
    let friend = Keypair::new();
    let offer = env.make_offer(1, Some(friend.pubkey()));
    let bob = env.bob.insecure_clone();

    let ix = env.take_offer_ix(&bob.pubkey(), offer, env.mint_b);
    assert_custom_error(env.send(&[ix], &[&bob]), TAKER_NOT_ALLOWED);
    assert_eq!(env.balance(&env.ata(&offer, &env.mint_a)), A_OFFERED);
}

macro_rules! for_each_token_program {
    ($($case:ident),* $(,)?) => {
        mod spl_token {
            $(#[test]
            fn $case() {
                super::$case(anchor_spl::token::ID)
            })*
        }
        mod token_2022 {
            $(#[test]
            fn $case() {
                super::$case(anchor_spl::token_2022::ID)
            })*
        }
    };
}

for_each_token_program!(
    make_offer_moves_tokens_into_vault,
    take_offer_swaps_tokens_and_closes_accounts,
    refund_returns_tokens_to_maker,
    refund_by_non_maker_fails,
    take_with_too_little_b_fails,
    double_take_fails,
    wrong_mint_b_fails,
    zero_amounts_fail,
    same_mint_fails,
    private_offer_rejects_stranger,
);
