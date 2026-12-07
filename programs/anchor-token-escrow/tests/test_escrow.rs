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
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
    solana_transaction_error::TransactionError,
};

const INITIAL_BALANCE: u64 = 1_000_000_000;
const A_OFFERED: u64 = 100_000_000;
const B_WANTED: u64 = 50_000_000;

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

for_each_token_program!(make_offer_moves_tokens_into_vault,);
