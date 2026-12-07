pub mod error;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use instructions::*;
pub use state::*;

declare_id!("4Jw62dYvhkbkJoTm63RXwYNywcPuSU6DfQaoTTxrHdWp");

#[program]
pub mod anchor_token_escrow {
    use super::*;

    pub fn make_offer(
        ctx: Context<MakeOffer>,
        id: u64,
        token_a_offered_amount: u64,
        token_b_wanted_amount: u64,
        allowed_taker: Option<Pubkey>,
    ) -> Result<()> {
        instructions::make_offer::handle_make_offer(
            ctx,
            id,
            token_a_offered_amount,
            token_b_wanted_amount,
            allowed_taker,
        )
    }

    pub fn take_offer(ctx: Context<TakeOffer>) -> Result<()> {
        instructions::take_offer::handle_take_offer(ctx)
    }

    pub fn refund_offer(ctx: Context<RefundOffer>) -> Result<()> {
        instructions::refund_offer::handle_refund_offer(ctx)
    }
}
