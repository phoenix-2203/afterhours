//! Shared types and cross-contract clients for the Afterhours contracts.
//! `Nav` mirrors `nav_attestor::Nav` field for field so their XDR matches;
//! the ticket types are defined here and used directly by the agent.
#![no_std]

use soroban_sdk::{contractclient, contracttype, Address, Env};

/// Fixed-point scale for prices and rates (7 decimals).
pub const SCALE: i128 = 10_000_000;

/// Mirrors `nav_attestor::Nav`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Nav {
    pub price: i128,
    pub timestamp: u64,
    pub sequence: u64,
}

#[contractclient(name = "NavClient")]
pub trait NavInterface {
    /// Latest NAV no older than `max_age` seconds; fails otherwise.
    fn price(env: Env, max_age: u64) -> Nav;
}

/// Status of a redemption ticket (defined here, used by the transfer agent).
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TicketStatus {
    Pending,
    Settled,
}

/// A redemption request held by the transfer agent until its cutoff.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ticket {
    pub holder: Address,
    pub payee: Address,
    pub shares: i128,
    pub settle_after: u64,
    pub status: TicketStatus,
    pub paid: i128,
}

#[contractclient(name = "TransferAgentClient")]
pub trait TransferAgentInterface {
    /// Next settlement cutoff strictly after `now`.
    fn next_settlement(env: Env, now: u64) -> u64;
    /// Holder hands `shares` to the agent for redemption; USDC goes to `payee`.
    fn request_redeem(env: Env, holder: Address, payee: Address, shares: i128) -> u64;
    fn ticket(env: Env, id: u64) -> Ticket;
}
