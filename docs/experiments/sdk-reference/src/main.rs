use soroban_sdk::{symbol_short, xdr::ToXdr, Address, Env, String};

#[path = "../../../../tests/fixtures/workspace/vault/src/keys/nested.rs"]
mod key;

fn print_xdr(label: &str, value: impl ToXdr, env: &Env) {
    let bytes: std::string::String = value
        .to_xdr(env)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    println!("{label} {bytes}");
}

fn main() {
    let env = Env::default();
    let address = Address::from_str(
        &env,
        "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM",
    );
    print_xdr("Config", key::Key::Config, &env);
    print_xdr(
        "Owner",
        key::Key::Owner(address.clone(), symbol_short!("TAG")),
        &env,
    );
    print_xdr(
        "Nested",
        (
            address,
            (symbol_short!("KEY"), String::from_str(&env, "KEY")),
        ),
        &env,
    );
}
