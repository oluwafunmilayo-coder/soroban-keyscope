#![no_std]
use soroban_sdk::{contract, contractimpl, symbol_short, Address, Env, String};

#[contract]
pub struct Registry;

#[contractimpl]
impl Registry {
    pub fn set(env: Env) {
        env.storage().instance().set(
            &(Address::from_str(&env, "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM"), (symbol_short!("KEY"), String::from_str(&env, "KEY"))),
            &true,
        );
    }
}
