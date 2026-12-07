pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use instructions::*;
pub use state::*;

declare_id!("4Jw62dYvhkbkJoTm63RXwYNywcPuSU6DfQaoTTxrHdWp");

#[program]
pub mod anchor_token_escrow {}
