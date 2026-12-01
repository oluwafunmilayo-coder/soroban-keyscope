use soroban_sdk::{contracttype, Address, Symbol};

#[contracttype]
pub enum Key {
    Config,
    Owner(Address, Symbol),
    Unused,
}
