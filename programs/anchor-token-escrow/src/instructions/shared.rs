use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    close_account, transfer_checked, CloseAccount, Mint, TokenAccount, TokenInterface,
    TransferChecked,
};

use crate::Offer;

pub fn transfer_tokens<'info>(
    from: &InterfaceAccount<'info, TokenAccount>,
    to: &InterfaceAccount<'info, TokenAccount>,
    amount: u64,
    mint: &InterfaceAccount<'info, Mint>,
    authority: AccountInfo<'info>,
    token_program: &Interface<'info, TokenInterface>,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    let accounts = TransferChecked {
        from: from.to_account_info(),
        mint: mint.to_account_info(),
        to: to.to_account_info(),
        authority,
    };
    let cpi_ctx = CpiContext::new_with_signer(token_program.key(), accounts, signer_seeds);
    transfer_checked(cpi_ctx, amount, mint.decimals)
}

pub fn release_vault<'info>(
    offer: &Account<'info, Offer>,
    vault: &InterfaceAccount<'info, TokenAccount>,
    mint_a: &InterfaceAccount<'info, Mint>,
    to: &InterfaceAccount<'info, TokenAccount>,
    rent_receiver: AccountInfo<'info>,
    token_program: &Interface<'info, TokenInterface>,
) -> Result<()> {
    let id_bytes = offer.id.to_le_bytes();
    let bump = [offer.bump];
    let seeds: &[&[u8]] = &[b"offer", offer.maker.as_ref(), &id_bytes, &bump];
    let signer_seeds = &[seeds];

    transfer_tokens(
        vault,
        to,
        vault.amount,
        mint_a,
        offer.to_account_info(),
        token_program,
        signer_seeds,
    )?;

    let accounts = CloseAccount {
        account: vault.to_account_info(),
        destination: rent_receiver,
        authority: offer.to_account_info(),
    };
    let cpi_ctx = CpiContext::new_with_signer(token_program.key(), accounts, signer_seeds);
    close_account(cpi_ctx)
}
