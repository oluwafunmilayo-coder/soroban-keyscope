use crate::VaultKey;
use soroban_sdk::{symbol_short, Address, Env};

pub(crate) fn save(env: &Env, owner: Address) {
    let key = VaultKey::Owner(owner, symbol_short!("TAG"));
    env.storage().temporary().set(&key, &3i128);
}
