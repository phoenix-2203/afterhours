//! NAV attestor: stores a fund's net asset value only when `threshold` of the
//! configured ed25519 signers have signed it.
//!
//! Each signature covers a domain tag, this contract's own address, the fund
//! asset, the price, the timestamp and a sequence number, so a signed price
//! cannot be replayed, reordered, or reused on another attestor or asset.
//!
//! Prices use 7 decimals (1.0000000 = 10_000_000), matching Stellar assets.
//! Configuration is fixed at deploy time; there is no admin.
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, xdr::ToXdr, Address, Bytes,
    BytesN, Env, Vec,
};

/// Domain separation tag included in every signed message.
pub const DOMAIN: &[u8] = b"AFTERHOURS_NAV_V1";
/// How far a signed timestamp may sit ahead of the ledger clock.
pub const MAX_FUTURE_SKEW: u64 = 60;

const DAY_LEDGERS: u32 = 17_280;
const TTL_THRESHOLD: u32 = 30 * DAY_LEDGERS;
const TTL_EXTEND_TO: u32 = 120 * DAY_LEDGERS;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    BadThreshold = 1,
    DuplicateSignerKey = 2,
    NotEnoughSignatures = 3,
    UnknownSigner = 4,
    SignersNotAscending = 5,
    NonPositivePrice = 6,
    SequenceNotIncreasing = 7,
    TimestampNotIncreasing = 8,
    TimestampInFuture = 9,
    NoPrice = 10,
    PriceTooOld = 11,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Nav {
    pub price: i128,
    pub timestamp: u64,
    pub sequence: u64,
}

/// One signature: `signer` is the index into the configured signer list.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sig {
    pub signer: u32,
    pub signature: BytesN<64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub asset: Address,
    pub signers: Vec<BytesN<32>>,
    pub threshold: u32,
}

#[contracttype]
enum Key {
    Config,
    Latest,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NavUpdated {
    #[topic]
    pub asset: Address,
    pub price: i128,
    pub timestamp: u64,
    pub sequence: u64,
    pub signers: u32,
}

#[contract]
pub struct NavAttestor;

#[contractimpl]
impl NavAttestor {
    pub fn __constructor(
        env: Env,
        asset: Address,
        signers: Vec<BytesN<32>>,
        threshold: u32,
    ) -> Result<(), Error> {
        let n = signers.len();
        if threshold == 0 || threshold > n || threshold * 2 <= n {
            // k must be a strict majority so two disjoint signer sets can't
            // both publish.
            return Err(Error::BadThreshold);
        }
        for i in 0..n {
            for j in (i + 1)..n {
                if signers.get_unchecked(i) == signers.get_unchecked(j) {
                    return Err(Error::DuplicateSignerKey);
                }
            }
        }
        env.storage().instance().set(
            &Key::Config,
            &Config {
                asset,
                signers,
                threshold,
            },
        );
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
        Ok(())
    }

    /// The exact bytes signers must sign for this price.
    pub fn message(env: Env, price: i128, timestamp: u64, sequence: u64) -> Bytes {
        let cfg = Self::config(env.clone());
        build_message(&env, &cfg.asset, price, timestamp, sequence)
    }

    /// Publish a signed price. Anyone may relay it; the signatures are the
    /// authorization. Signature indices must be strictly ascending.
    pub fn submit(
        env: Env,
        price: i128,
        timestamp: u64,
        sequence: u64,
        sigs: Vec<Sig>,
    ) -> Result<Nav, Error> {
        let cfg = Self::config(env.clone());
        if price <= 0 {
            return Err(Error::NonPositivePrice);
        }
        if timestamp > env.ledger().timestamp().saturating_add(MAX_FUTURE_SKEW) {
            return Err(Error::TimestampInFuture);
        }
        if let Some(last) = env.storage().instance().get::<_, Nav>(&Key::Latest) {
            if sequence <= last.sequence {
                return Err(Error::SequenceNotIncreasing);
            }
            if timestamp <= last.timestamp {
                return Err(Error::TimestampNotIncreasing);
            }
        }
        if sigs.len() < cfg.threshold {
            return Err(Error::NotEnoughSignatures);
        }

        let msg = build_message(&env, &cfg.asset, price, timestamp, sequence);
        let mut prev: Option<u32> = None;
        for s in sigs.iter() {
            if let Some(p) = prev {
                if s.signer <= p {
                    return Err(Error::SignersNotAscending);
                }
            }
            prev = Some(s.signer);
            let key = cfg.signers.get(s.signer).ok_or(Error::UnknownSigner)?;
            // Traps on an invalid signature, failing the whole call.
            env.crypto().ed25519_verify(&key, &msg, &s.signature);
        }

        let nav = Nav {
            price,
            timestamp,
            sequence,
        };
        env.storage().instance().set(&Key::Latest, &nav);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
        NavUpdated {
            asset: cfg.asset,
            price,
            timestamp,
            sequence,
            signers: sigs.len(),
        }
        .publish(&env);
        Ok(nav)
    }

    /// Latest attested NAV, if any.
    pub fn latest(env: Env) -> Option<Nav> {
        env.storage().instance().get(&Key::Latest)
    }

    /// Latest NAV, failing if none exists or it is older than `max_age` seconds.
    pub fn price(env: Env, max_age: u64) -> Result<Nav, Error> {
        let nav: Nav = env
            .storage()
            .instance()
            .get(&Key::Latest)
            .ok_or(Error::NoPrice)?;
        let now = env.ledger().timestamp();
        if now > nav.timestamp && now - nav.timestamp > max_age {
            return Err(Error::PriceTooOld);
        }
        Ok(nav)
    }

    pub fn config(env: Env) -> Config {
        env.storage().instance().get(&Key::Config).unwrap()
    }
}

fn build_message(env: &Env, asset: &Address, price: i128, timestamp: u64, sequence: u64) -> Bytes {
    let mut msg = Bytes::from_slice(env, DOMAIN);
    msg.append(&env.current_contract_address().to_xdr(env));
    msg.append(&asset.clone().to_xdr(env));
    msg.extend_from_array(&price.to_be_bytes());
    msg.extend_from_array(&timestamp.to_be_bytes());
    msg.extend_from_array(&sequence.to_be_bytes());
    msg
}

#[cfg(test)]
mod test;
