//! The instrument bank (`Misc/Bank.cpp`) on a scratch folder tree. The
//! same rules were compared against Zyn's own `Bank` on its instrument
//! banks plus such a tree (`tools/reference/dump_bank.cpp` against
//! `examples/dump_bank.rs`): identical output.

use std::fs;
use std::path::PathBuf;

use ferrozyn_engine::misc::bank::{BANK_SIZE, Bank};
use ferrozyn_engine::util::cxx_sort;

fn tree(name: &str, files: &[&str]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    for f in files {
        let p = root.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        if f.ends_with('/') {
            fs::create_dir_all(&p).unwrap();
        } else {
            fs::write(&p, "x").unwrap();
        }
    }
    root
}

fn root_str(p: &std::path::Path) -> String {
    format!("{}/", p.display())
}

fn slot_of(b: &Bank, file: &str) -> Option<usize> {
    b.ins.iter().position(|i| i.filename.ends_with(file))
}

#[test]
fn slots_follow_the_file_numbers() {
    let r = tree(
        "bank-slots",
        &[
            "B/0001-A.xiz",
            "B/0001-B.xiz",
            "B/0005-Five Pad.xiz",
            "B/Foo.xiz",
            "B/0170-High.xiz",
            "B/0002-Two.xiz.bak",
            "B/notes.txt",
            "B/0009-dir.xiz/",
        ],
    );
    let mut b = Bank::new(vec![root_str(&r)], "");
    assert_eq!(b.banks.len(), 1);
    assert_eq!(b.loadbank(&b.banks[0].dir.clone()), 0);
    assert_eq!(b.ins[4].name, "Five Pad");
    // `.xiz` anywhere in the name counts, and the stem drops one extension.
    assert_eq!(slot_of(&b, "0002-Two.xiz.bak"), Some(1));
    assert_eq!(b.ins[1].name, "Two.xiz");
    // A folder named like an instrument is listed too, as in Zyn.
    assert_eq!(slot_of(&b, "0009-dir.xiz"), Some(8));
    // Unnumbered files, numbers past the bank and the loser of a slot go
    // to the highest free slots.
    let mut high: Vec<usize> =
        ["Foo.xiz", "0170-High.xiz"].iter().map(|f| slot_of(&b, f).unwrap()).collect();
    let (a, bb) = (slot_of(&b, "0001-A.xiz").unwrap(), slot_of(&b, "0001-B.xiz").unwrap());
    high.push(a.max(bb));
    high.sort_unstable();
    assert_eq!(a.min(bb), 0);
    assert_eq!(high, vec![BANK_SIZE - 3, BANK_SIZE - 2, BANK_SIZE - 1]);
    assert!(slot_of(&b, "notes.txt").is_none());
}

#[test]
fn banks_are_found_sorted_and_numbered() {
    let r1 = tree("bank-root1", &["Pads/0001-a.xiz", "Zeta/0001-z.xiz", "Empty/.bankdir", "Nothing/readme.txt"]);
    let r2 = tree("bank-root2", &["Pads/0001-b.xiz", ".hidden/0001-h.xiz", "Alpha/0003-c.xiz"]);
    let b = Bank::new(vec![root_str(&r1), root_str(&r2), String::new()], "");
    let names: Vec<&str> = b.banks.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "Empty", "Pads[1]", "Pads[2]", "Zeta"]);
    // A root without a trailing '/' runs into its folders' names, as in Zyn.
    let c = Bank::new(vec![r1.display().to_string()], "");
    assert!(c.banks.is_empty());
}

#[test]
fn bank_select_and_programs() {
    let r = tree("bank-select", &["A/0001-a1.xiz", "A/0002-a2.xiz", "B/0001-b1.xiz", "B/0129-b129.xiz"]);
    let mut b = Bank::new(vec![root_str(&r)], &format!("{}/A", r.display()));
    assert_eq!(b.bankpos, 0, "the current bank is selected");
    assert_eq!(b.program(1).unwrap().1, "a2");
    // CC 0 as the plugin sends it: msb, then bank_select.
    b.set_msb(1);
    b.bank_select(1);
    assert_eq!(b.bank_msb, 1);
    assert_eq!(b.program(0).unwrap().1, "b1");
    // CC 32 picks the upper half; an empty slot has no file.
    b.set_lsb(5);
    assert_eq!(b.bank_lsb, 1);
    assert_eq!(b.program(0).unwrap().1, "b129");
    assert_eq!(b.program(1).unwrap().0, "");
    assert!(b.program(40).is_none(), "past slot 160");
    // A bank number with no bank changes nothing.
    b.set_msb(9);
    b.bank_select(9);
    assert_eq!(b.bankpos, 1);
}

/// libstdc++'s `std::sort` of the arrays `build-port/sortcheck/s.cpp` makes,
/// for two of them; the whole run of 300 matched.
#[test]
fn cxx_sort_is_libstdcxx() {
    let mut s: u32 = 1;
    let mut got = Vec::new();
    for t in 0..41usize {
        let n = t;
        let mut v: Vec<(i32, i32)> = Vec::new();
        for i in 0..n {
            s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let k = match t % 3 {
                0 => ((s >> 16) % 3) as i32,
                1 => ((s >> 16) % 50) as i32,
                _ => (n - i) as i32,
            };
            v.push((k, i as i32));
        }
        cxx_sort(&mut v, |a, b| a.0 < b.0);
        got.push(v.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    assert_eq!(got[18], [9, 17, 14, 11, 10, 4, 2, 5, 6, 0, 3, 12, 13, 16, 1, 7, 8, 15]);
    assert_eq!(
        got[40],
        [
            35, 25, 4, 32, 24, 15, 23, 22, 36, 8, 9, 29, 37, 34, 30, 33, 11, 39, 16, 38, 26, 17, 19, 3, 20, 31, 18, 0,
            2, 10, 28, 12, 7, 6, 13, 5, 1, 21, 27, 14
        ]
    );
}

/// `loadPart` + `/load-part`: the new instrument, the old part's mixer and
/// MIDI settings, the slot's name. (Rendered against Zyn with
/// `--program`: `build-port/program-tests.sh`.)
#[test]
fn program_change_keeps_the_part_settings() {
    use ferrozyn_engine::globals::SynthT;
    use ferrozyn_engine::misc::master::Master;
    use ferrozyn_engine::ports::Value;
    use ferrozyn_engine::util::PrngState;

    let xiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../_dev_/zynaddsubfx/instruments/banks/Pads/0033-Synth Pad 1.xiz");
    if !xiz.exists() {
        eprintln!("skipped: no _dev_ banks");
        return;
    }
    let mut m = Master::new(SynthT::default());
    m.set_port("/part0/Pvolume", Value::I(70));
    m.set_port("/part0/Prcvchn", Value::I(3));
    m.set_port("/part0/Pkeylimit", Value::I(7));
    let mut p = Master::build_part(&m.synth, 0, xiz.to_str().unwrap(), &mut PrngState::default());
    assert!(p.kit[0].Ppadenabled, "the instrument loaded");
    m.swap_part(0, &mut p, "From the bank");
    assert_eq!(m.get_port("/part0/Pvolume"), Some(Value::I(70)));
    assert_eq!(m.part[0].Prcvchn, 3);
    assert_eq!(m.part[0].Pkeylimit, 7);
    assert_eq!(m.part[0].Pname, "From the bank");
    assert!(m.part[0].kit[0].Ppadenabled);
    assert!(!p.kit[0].Ppadenabled, "the old part came back");

    // An empty slot: a part at its defaults.
    let mut q = Master::build_part(&m.synth, 0, "", &mut PrngState::default());
    m.swap_part(0, &mut q, "");
    assert!(!m.part[0].kit[0].Ppadenabled);
    assert_eq!(m.part[0].Pname, "");
}
