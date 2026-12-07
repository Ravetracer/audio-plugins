//! Loading whole projects (`Master::getfromXML`) against the original C++
//! (`tools/reference/dump_master_xml.cpp`).
//!
//! Each fixture in `fixtures/master_xml/` lists what the C++ `loadXML`
//! parsed from one of Zyn's example projects: the master settings, the
//! tuning, every part's part-level parameters and controller, and the
//! effects with their routing. The port loads the same project and writes
//! the same lines; they must match exactly (floats by bit pattern).
//!
//! The projects come from `_dev_/zynaddsubfx`; without it the tests skip.

use ferrozyn_engine::effects::effect_mgr::EffectMgr;
use ferrozyn_engine::globals::*;
use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::xml::XmlWrapper;
use std::fmt::Write;
use std::path::PathBuf;

const PROJECTS: &[&str] = &[
    "src/Tests/guitar-adnote.xmz",
    "instruments/examples/Split_keyboard.xmz",
    "instruments/examples/photons.xmz",
    "instruments/examples/Legatto 1.xmz",
    "instruments/examples/Arpeggio Flange 2.xmz",
    "instruments/examples/bent_synth.xmz",
];

fn zyn_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../_dev_/zynaddsubfx")
}

fn fixture(project: &str) -> PathBuf {
    let name = project.rsplit('/').next().unwrap().trim_end_matches(".xmz").replace(' ', "_");
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/master_xml").join(name + ".txt")
}

fn new_master() -> Master {
    Master::new(SynthT::new(48000, 256, 1024))
}

fn effect(o: &mut String, pre: &str, e: &EffectMgr) {
    writeln!(o, "{pre}.type {}", e.geteffect()).unwrap();
    if e.geteffect() == 0 {
        return;
    }
    writeln!(o, "{pre}.preset {}", e.getpreset()).unwrap();
    write!(o, "{pre}.pars").unwrap();
    for n in 0..16 {
        write!(o, " {}", e.geteffectparrt(n)).unwrap();
    }
    writeln!(o).unwrap();
}

/// The same lines as `dump()` in dump_master_xml.cpp.
fn dump(m: &Master) -> String {
    let mut o = String::new();
    let b = |f: f32| format!("0x{:08x}", f.to_bits());
    writeln!(o, "volume {}", b(m.Volume)).unwrap();
    writeln!(o, "keyshift {}", m.Pkeyshift).unwrap();
    writeln!(o, "nrpn_receive {}", m.ctl.NRPN.receive as i32).unwrap();

    let mt = &m.microtonal;
    writeln!(o, "micro.enabled {}", mt.Penabled as i32).unwrap();
    writeln!(o, "micro.name {}", mt.Pname).unwrap();
    writeln!(o, "micro.octavesize {}", mt.octavesize).unwrap();
    writeln!(o, "micro.anote {}", mt.PAnote).unwrap();
    writeln!(o, "micro.afreq {}", b(mt.PAfreq)).unwrap();
    writeln!(o, "micro.finedetune {}", mt.Pglobalfinedetune).unwrap();
    writeln!(o, "micro.invert {} {}", mt.Pinvertupdown as i32, mt.Pinvertupdowncenter).unwrap();
    writeln!(o, "micro.mapsize {} {}", mt.Pmapsize, mt.Pmappingenabled as i32).unwrap();

    for (p, pt) in m.part.iter().enumerate() {
        writeln!(o, "part{p}.enabled {}", pt.Penabled as i32).unwrap();
        writeln!(o, "part{p}.rcvchn {}", pt.Prcvchn).unwrap();
        if !pt.Penabled {
            continue;
        }
        writeln!(o, "part{p}.volume {}", b(pt.Volume)).unwrap();
        writeln!(o, "part{p}.gain {}", b(pt.gain)).unwrap();
        writeln!(o, "part{p}.panning {} {}", pt.Ppanning, b(pt.panning)).unwrap();
        writeln!(o, "part{p}.keys {} {} {}", pt.Pminkey, pt.Pmaxkey, pt.Pkeyshift).unwrap();
        writeln!(o, "part{p}.velocity {} {}", pt.Pvelsns, pt.Pveloffs).unwrap();
        writeln!(o, "part{p}.modes {} {} {}", pt.Pnoteon as i32, pt.Ppolymode as i32, pt.Plegatomode as i32)
            .unwrap();
        writeln!(o, "part{p}.limits {} {}", pt.Pkeylimit, pt.Pvoicelimit).unwrap();
        writeln!(o, "part{p}.kitmode {} {}", pt.Pkitmode, pt.Pdrummode as i32).unwrap();
        writeln!(o, "part{p}.name {}", pt.Pname).unwrap();
        write!(o, "part{p}.kit").unwrap();
        for k in &pt.kit {
            write!(
                o,
                " {}{}{}{}",
                k.Penabled as i32, k.Padenabled as i32, k.Psubenabled as i32, k.Ppadenabled as i32
            )
            .unwrap();
        }
        writeln!(o).unwrap();
        let c = &pt.ctl;
        writeln!(
            o,
            "part{p}.ctl.pitchwheel {} {} {}",
            c.pitchwheel.bendrange, c.pitchwheel.bendrange_down, c.pitchwheel.is_split as i32
        )
        .unwrap();
        writeln!(
            o,
            "part{p}.ctl.depths {} {} {} {} {} {} {}",
            c.panning.depth,
            c.filtercutoff.depth,
            c.filterq.depth,
            c.bandwidth.depth,
            c.modwheel.depth,
            c.resonancecenter.depth,
            c.resonancebandwidth.depth
        )
        .unwrap();
        writeln!(
            o,
            "part{p}.ctl.receive {} {} {} {} {}",
            c.expression.receive as i32,
            c.fmamp.receive as i32,
            c.volume.receive as i32,
            c.sustain.receive as i32,
            c.modwheel.exponential as i32
        )
        .unwrap();
        let pc = &c.portamento;
        writeln!(
            o,
            "part{p}.ctl.portamento {} {} {} {} {} {} {} {} {} {}",
            pc.receive as i32,
            pc.automode as i32,
            pc.time,
            pc.pitchthresh,
            pc.pitchthreshtype as i32,
            pc.portamento as i32,
            pc.updowntimestretch,
            pc.proportional as i32,
            pc.propRate,
            pc.propDepth
        )
        .unwrap();
        for n in 0..NUM_PART_EFX {
            let pre = format!("part{p}.efx{n}");
            effect(&mut o, &pre, &pt.partefx[n]);
            writeln!(o, "{pre}.route {} {}", pt.Pefxroute[n], pt.Pefxbypass[n] as i32).unwrap();
        }
    }

    for n in 0..NUM_SYS_EFX {
        let pre = format!("sysefx{n}");
        effect(&mut o, &pre, &m.sysefx[n]);
        write!(o, "{pre}.vol").unwrap();
        for v in &m.Psysefxvol[n] {
            write!(o, " {v}").unwrap();
        }
        write!(o, "\n{pre}.send").unwrap();
        for v in &m.Psysefxsend[n] {
            write!(o, " {v}").unwrap();
        }
        writeln!(o).unwrap();
    }
    for n in 0..NUM_INS_EFX {
        let pre = format!("insefx{n}");
        writeln!(o, "{pre}.part {}", m.Pinsparts[n]).unwrap();
        effect(&mut o, &pre, &m.insefx[n]);
    }
    o
}

fn compare(project: &str, got: &str, want: &str) {
    let mut bad = Vec::new();
    let g: Vec<&str> = got.lines().collect();
    let w: Vec<&str> = want.lines().collect();
    for i in 0..g.len().max(w.len()) {
        let (a, b) = (g.get(i).copied().unwrap_or("<none>"), w.get(i).copied().unwrap_or("<none>"));
        if a != b {
            bad.push(format!("  port: {a}\n  C++:  {b}"));
        }
    }
    assert!(bad.is_empty(), "{project}: {} lines differ\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn projects_load_as_in_cpp() {
    if !zyn_dir().is_dir() {
        eprintln!("skipped: {} is missing", zyn_dir().display());
        return;
    }
    for project in PROJECTS {
        let mut m = new_master();
        m.load_xml(&zyn_dir().join(project)).unwrap_or_else(|e| panic!("{project}: {e}"));
        let want = std::fs::read_to_string(fixture(project)).unwrap();
        compare(project, &dump(&m), &want);
    }
}

/// `add2XML` followed by `getfromXML` gives back what was loaded.
#[test]
fn projects_survive_a_save_load_round_trip() {
    if !zyn_dir().is_dir() {
        eprintln!("skipped: {} is missing", zyn_dir().display());
        return;
    }
    for project in PROJECTS {
        let mut a = new_master();
        a.load_xml(&zyn_dir().join(project)).unwrap_or_else(|e| panic!("{project}: {e}"));

        let mut xml = XmlWrapper::new();
        xml.beginbranch("MASTER");
        a.add2_xml(&mut xml);
        xml.endbranch();
        let text = xml.get_xml_data();
        // For checking the saved files with the C++ dump program.
        if let Ok(dir) = std::env::var("MASTER_XML_SAVE_DIR") {
            let name = project.rsplit('/').next().unwrap();
            std::fs::write(PathBuf::from(dir).join(name), &text).unwrap();
        }

        let mut b = new_master();
        let mut xml = XmlWrapper::new();
        xml.put_xml_data(&text).unwrap();
        assert!(xml.enterbranch("MASTER"));
        b.getfrom_xml(&mut xml);
        xml.exitbranch();
        b.initialize_rt();

        compare(project, &dump(&b), &dump(&a));

        // Saving the reloaded project gives the same document.
        let mut xml = XmlWrapper::new();
        xml.beginbranch("MASTER");
        b.add2_xml(&mut xml);
        xml.endbranch();
        assert!(xml.get_xml_data() == text, "{project}: the second save differs from the first");
    }
}
