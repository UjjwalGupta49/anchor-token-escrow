use anchor_lang::prelude::*;

#[error_code]
pub enum EscrowError {
    #[msg("Amount must be greater than zero")]
    ZeroAmount,
    #[msg("Token A and token B must be different mints")]
    SameMint,
    #[msg("This offer is reserved for a different taker")]
    TakerNotAllowed,
}
