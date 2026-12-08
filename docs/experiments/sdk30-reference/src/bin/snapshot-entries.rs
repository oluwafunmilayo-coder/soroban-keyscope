use serde_json::{json, Value};
use std::{error::Error, io};
use stellar_xdr::{
    LedgerEntry, LedgerEntryData, LedgerKey, LedgerKeyContractData, Limits, WriteXdr,
};

fn main() -> Result<(), Box<dyn Error>> {
    let snapshot: Value = serde_json::from_reader(io::stdin().lock())?;
    let ledger = &snapshot["ledger"];
    if ledger["protocol_version"].as_u64() != Some(30) {
        return Err("expected an SDK host snapshot using protocol 30".into());
    }
    let rows = ledger["ledger_entries"]
        .as_array()
        .ok_or("missing snapshot ledger entries")?;
    let mut entries = Vec::new();
    for row in rows {
        let entry: LedgerEntry = serde_json::from_value(row["entry"].clone())?;
        let LedgerEntryData::ContractData(data) = &entry.data else {
            continue;
        };
        let key = LedgerKey::ContractData(LedgerKeyContractData {
            contract: data.contract.clone(),
            key: data.key.clone(),
            durability: data.durability,
        });
        entries.push(json!({
            "key": key.to_xdr_base64(Limits::none())?,
            "xdr": entry.data.to_xdr_base64(Limits::none())?,
            "lastModifiedLedgerSeq": entry.last_modified_ledger_seq,
            "liveUntilLedgerSeq": row["live_until"],
        }));
    }
    if entries.is_empty() {
        return Err("snapshot contains no contract data".into());
    }
    serde_json::to_writer_pretty(
        io::stdout().lock(),
        &json!({"result": {"entries": entries}}),
    )?;
    Ok(())
}
