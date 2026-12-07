//! Lists what [`Bank`] finds under the given root folders, in the format of
//! `tools/reference/dump_bank.cpp`, for comparing the two.
//!
//!   cargo run --example dump_bank -- root/...

use ferrozyn_engine::misc::bank::{BANK_SIZE, Bank};

fn main() {
    let roots: Vec<String> = std::env::args().skip(1).collect();
    let mut bank = Bank::new(roots, "");
    for (i, b) in bank.banks.iter().enumerate() {
        println!("bank {i} {} {}", b.name, b.dir);
    }
    let dirs: Vec<String> = bank.banks.iter().map(|b| b.dir.clone()).collect();
    for dir in dirs {
        let r = bank.loadbank(&dir);
        println!("load {dir} -> {r} msb {}", bank.bank_msb);
        for (s, ins) in bank.ins.iter().enumerate().take(BANK_SIZE) {
            if !ins.filename.is_empty() {
                println!("  {s} {} | {}", ins.name, ins.filename);
            }
        }
    }
}
