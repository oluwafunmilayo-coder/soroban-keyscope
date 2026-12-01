#![no_std]

use soroban_sdk::{contract, contractimpl, symbol_short, Address, Env, Symbol};

mod keys;
mod writes;

const STATE: Symbol = symbol_short!("STATE");
pub use keys::nested::Key as VaultKey;

#[contract]
pub struct Vault;

#[contractimpl]
impl Vault {
    pub fn store(env: Env, owner: Address) {
        env.storage().instance().set(&VaultKey::Config, &true);
        env.storage().persistent().set(&VaultKey::Config, &false);
        writes::save(&env, owner);
        env.storage().instance().set(&STATE, &1u32);
        env.storage().instance().get::<_, u32>(&STATE);
        env.storage().instance().extend_ttl(8, 16);
    }
}

mod other {
    use soroban_sdk::{contract, contractimpl, Env};

    #[contract]
    pub struct Other;

    #[contractimpl]
    impl Other {
        pub fn save(env: Env) {
            env.storage().instance().set(&crate::VaultKey::Config, &7u32);
        }
    }
}

#[cfg(test)]
mod excluded_tests {
    compile_error!("the analyzer excludes test-only modules");
}
