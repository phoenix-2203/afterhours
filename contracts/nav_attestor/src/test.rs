extern crate std;

use super::*;
use ed25519_dalek::{Signer, SigningKey};
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    vec, Address, BytesN, Env,
};

const ONE: i128 = 10_000_000;

struct Setup {
    env: Env,
    client: NavAttestorClient<'static>,
    keys: std::vec::Vec<SigningKey>,
    asset: Address,
}

fn key(i: u8) -> SigningKey {
    SigningKey::from_bytes(&[i + 1; 32])
}

fn setup() -> Setup {
    let env = Env::default();
    env.ledger().set_timestamp(1_800_000_000);
    let keys: std::vec::Vec<SigningKey> = (0..3).map(key).collect();
    let asset = Address::generate(&env);
    let mut pubs = Vec::new(&env);
    for k in &keys {
        pubs.push_back(BytesN::from_array(&env, &k.verifying_key().to_bytes()));
    }
    let id = env.register(NavAttestor, (asset.clone(), pubs, 2u32));
    let client = NavAttestorClient::new(&env, &id);
    Setup {
        env,
        client,
        keys,
        asset,
    }
}

fn sign(s: &Setup, who: &[u32], price: i128, ts: u64, seq: u64) -> Vec<Sig> {
    sign_with(&s.env, &s.client, &s.keys, who, price, ts, seq)
}

fn sign_with(
    env: &Env,
    client: &NavAttestorClient,
    keys: &[SigningKey],
    who: &[u32],
    price: i128,
    ts: u64,
    seq: u64,
) -> Vec<Sig> {
    let msg = client.message(&price, &ts, &seq);
    let mut buf = std::vec![0u8; msg.len() as usize];
    msg.copy_into_slice(&mut buf);
    let mut out = Vec::new(env);
    for &i in who {
        let sig = keys[i as usize].sign(&buf).to_bytes();
        out.push_back(Sig {
            signer: i,
            signature: BytesN::from_array(env, &sig),
        });
    }
    out
}

#[test]
fn two_of_three_signatures_accepted() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 2], ONE, now, 1);
    let nav = s.client.submit(&ONE, &now, &1, &sigs);
    assert_eq!(nav.price, ONE);
    assert_eq!(s.client.latest(), Some(nav.clone()));
    assert_eq!(s.client.price(&3600), nav);
}

#[test]
fn three_of_three_accepted() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 1, 2], ONE, now, 1);
    s.client.submit(&ONE, &now, &1, &sigs);
}

#[test]
fn one_of_three_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[1], ONE, now, 1);
    assert_eq!(
        s.client.try_submit(&ONE, &now, &1, &sigs),
        Err(Ok(Error::NotEnoughSignatures))
    );
}

#[test]
fn same_signer_twice_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[1, 1], ONE, now, 1);
    assert_eq!(
        s.client.try_submit(&ONE, &now, &1, &sigs),
        Err(Ok(Error::SignersNotAscending))
    );
}

#[test]
fn unknown_signer_index_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let mut sigs = sign(&s, &[0], ONE, now, 1);
    sigs.push_back(Sig {
        signer: 7,
        signature: BytesN::from_array(&s.env, &[0; 64]),
    });
    assert_eq!(
        s.client.try_submit(&ONE, &now, &1, &sigs),
        Err(Ok(Error::UnknownSigner))
    );
}

#[test]
#[should_panic]
fn tampered_price_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 1], ONE, now, 1);
    // Signed 1.00, submitted 1.05.
    s.client.submit(&(ONE + ONE / 20), &now, &1, &sigs);
}

#[test]
#[should_panic]
fn outsider_key_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let outsider = [key(0), key(9)];
    // Index 1 claims to be signer 1 but was signed by an outsider key.
    let sigs = sign_with(&s.env, &s.client, &outsider, &[0, 1], ONE, now, 1);
    s.client.submit(&ONE, &now, &1, &sigs);
}

#[test]
fn replayed_nav_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 1], ONE, now, 1);
    s.client.submit(&ONE, &now, &1, &sigs);
    assert_eq!(
        s.client.try_submit(&ONE, &now, &1, &sigs),
        Err(Ok(Error::SequenceNotIncreasing))
    );
}

#[test]
fn out_of_order_sequence_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let newer = sign(&s, &[0, 1], ONE, now, 5);
    s.client.submit(&ONE, &now, &5, &newer);
    let older = sign(&s, &[0, 1], ONE, now + 10, 4);
    assert_eq!(
        s.client.try_submit(&ONE, &(now + 10), &4, &older),
        Err(Ok(Error::SequenceNotIncreasing))
    );
}

#[test]
fn older_timestamp_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let a = sign(&s, &[0, 1], ONE, now, 1);
    s.client.submit(&ONE, &now, &1, &a);
    let b = sign(&s, &[0, 1], ONE, now - 5, 2);
    assert_eq!(
        s.client.try_submit(&ONE, &(now - 5), &2, &b),
        Err(Ok(Error::TimestampNotIncreasing))
    );
}

#[test]
fn future_timestamp_rejected() {
    let s = setup();
    let ts = s.env.ledger().timestamp() + MAX_FUTURE_SKEW + 1;
    let sigs = sign(&s, &[0, 1], ONE, ts, 1);
    assert_eq!(
        s.client.try_submit(&ONE, &ts, &1, &sigs),
        Err(Ok(Error::TimestampInFuture))
    );
}

#[test]
fn non_positive_price_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 1], 0, now, 1);
    assert_eq!(
        s.client.try_submit(&0, &now, &1, &sigs),
        Err(Ok(Error::NonPositivePrice))
    );
}

#[test]
fn stale_nav_rejected() {
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 1], ONE, now, 1);
    s.client.submit(&ONE, &now, &1, &sigs);
    s.env.ledger().set_timestamp(now + 26 * 3600 + 1);
    assert_eq!(
        s.client.try_price(&(26 * 3600)),
        Err(Ok(Error::PriceTooOld))
    );
    // A weekend allowance (74 h) still accepts it.
    assert!(s.client.try_price(&(74 * 3600)).is_ok());
}

#[test]
fn no_price_yet() {
    let s = setup();
    assert_eq!(s.client.latest(), None);
    assert_eq!(s.client.try_price(&3600), Err(Ok(Error::NoPrice)));
}

#[test]
#[should_panic]
fn cross_contract_nav_rejected() {
    // Signatures made for attestor A must not work on attestor B with the
    // same signers and asset.
    let s = setup();
    let cfg = s.client.config();
    let b_id = s
        .env
        .register(NavAttestor, (s.asset.clone(), cfg.signers, 2u32));
    let b = NavAttestorClient::new(&s.env, &b_id);
    let now = s.env.ledger().timestamp();
    let sigs_for_a = sign(&s, &[0, 1], ONE, now, 1);
    b.submit(&ONE, &now, &1, &sigs_for_a);
}

#[test]
#[should_panic]
fn cross_asset_nav_rejected() {
    let s = setup();
    let cfg = s.client.config();
    let other_asset = Address::generate(&s.env);
    let b_id = s
        .env
        .register(NavAttestor, (other_asset, cfg.signers, 2u32));
    let b = NavAttestorClient::new(&s.env, &b_id);
    let now = s.env.ledger().timestamp();
    let sigs_for_a = sign(&s, &[0, 1], ONE, now, 1);
    b.submit(&ONE, &now, &1, &sigs_for_a);
}

fn pubs3(env: &Env) -> Vec<BytesN<32>> {
    vec![
        env,
        BytesN::from_array(env, &key(0).verifying_key().to_bytes()),
        BytesN::from_array(env, &key(1).verifying_key().to_bytes()),
        BytesN::from_array(env, &key(2).verifying_key().to_bytes()),
    ]
}

#[test]
#[should_panic]
fn zero_threshold_rejected_at_deploy() {
    let env = Env::default();
    env.register(NavAttestor, (Address::generate(&env), pubs3(&env), 0u32));
}

#[test]
#[should_panic]
fn minority_threshold_rejected_at_deploy() {
    let env = Env::default();
    env.register(NavAttestor, (Address::generate(&env), pubs3(&env), 1u32));
}

#[test]
#[should_panic]
fn threshold_above_signers_rejected_at_deploy() {
    let env = Env::default();
    env.register(NavAttestor, (Address::generate(&env), pubs3(&env), 4u32));
}

#[test]
#[should_panic]
fn duplicate_signer_key_rejected_at_deploy() {
    let env = Env::default();
    let p = pubs3(&env);
    let dup = vec![
        &env,
        p.get(0).unwrap(),
        p.get(0).unwrap(),
        p.get(1).unwrap(),
    ];
    env.register(NavAttestor, (Address::generate(&env), dup, 2u32));
}

#[test]
fn event_emitted_on_update() {
    use soroban_sdk::testutils::Events;
    let s = setup();
    let now = s.env.ledger().timestamp();
    let sigs = sign(&s, &[0, 1], ONE, now, 1);
    s.client.submit(&ONE, &now, &1, &sigs);
    assert_eq!(s.env.events().all().events().len(), 1);
}
