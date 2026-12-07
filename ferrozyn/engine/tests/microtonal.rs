//! `Microtonal` against the C++ (`fixtures/envlfo/microtonal.txt`): note
//! frequencies for the default tuning, edited tunings and mappings, loaded
//! `.scl`/`.kbm` files, the text conversions, and the XML round trip
//! (`xml_microtonal.xml`, `xml_microtonal_loaded.txt`).

mod envlfo_util;

use envlfo_util::*;
use ferrozyn_engine::misc::microtonal::{KbmInfo, Microtonal, SclInfo};
use ferrozyn_engine::xml::XmlWrapper;

/// `|` is a newline, `_` a space, `%80` the byte 0x80.
fn unbar(s: &str) -> Vec<u8> {
    let s = s.replace('|', "\n").replace('_', " ");
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"%80") {
            out.push(0x80);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// `applyMicro` in the dump: returns the last loader/parser result.
fn apply(m: &mut Microtonal, toks: &[(String, String)]) -> i32 {
    let mut ret = 0;
    for (k, v) in toks {
        let i = || v.parse::<i32>().unwrap();
        match k.as_str() {
            "en" => m.Penabled = i() != 0,
            "anote" => m.PAnote = i() as u8,
            "afreq" => m.PAfreq = v.parse().unwrap(),
            "shift" => m.Pscaleshift = i() as u8,
            "first" => m.Pfirstkey = i() as u8,
            "last" => m.Plastkey = i() as u8,
            "mid" => m.Pmiddlenote = i() as u8,
            "mapen" => m.Pmappingenabled = i() != 0,
            "fine" => m.Pglobalfinedetune = i() as u8,
            "inv" => m.Pinvertupdown = i() != 0,
            "invc" => m.Pinvertupdowncenter = i() as u8,
            "tun" => ret = m.texttotunings_bytes(&unbar(v)),
            "map" => m.texttomapping_bytes(&unbar(v)),
            "scl" => {
                let mut scl = SclInfo::default();
                ret = Microtonal::loadscl(&mut scl, &fixture_dir().join(v));
                if ret == 0 {
                    m.paste_scl(&scl);
                }
            }
            "kbm" => {
                let mut kbm = KbmInfo::default();
                ret = Microtonal::loadkbm(&mut kbm, &fixture_dir().join(v));
                if ret == 0 {
                    m.paste_kbm(&kbm);
                }
            }
            _ => {}
        }
    }
    ret
}

/// Checks the state lines of one case (`dumpMicroState`).
fn check_state(what: &str, m: &Microtonal, lines: &[String]) {
    assert_eq!(line(lines, "name"), format!("{}|{}", m.Pname, m.Pcomment), "{what}: name");

    let par: Vec<&str> = line(lines, "par").split_whitespace().collect();
    let want: Vec<i64> = par
        .iter()
        .enumerate()
        .map(|(i, x)| if i == 4 { hexf(x).to_bits() as i64 } else { x.parse().unwrap() })
        .collect();
    let got: Vec<i64> = vec![
        m.Pinvertupdown as i64,
        m.Pinvertupdowncenter as i64,
        m.Penabled as i64,
        m.PAnote as i64,
        m.PAfreq.to_bits() as i64,
        m.Pscaleshift as i64,
        m.Pfirstkey as i64,
        m.Plastkey as i64,
        m.Pmiddlenote as i64,
        m.Pmapsize as i64,
        m.Pmappingenabled as i64,
        m.Pglobalfinedetune as i64,
    ];
    assert_eq!(got, want, "{what}: parameters");

    let oct: Vec<&str> = line(lines, "oct").split_whitespace().collect();
    assert_eq!(oct[0].parse::<u8>().unwrap(), m.octavesize, "{what}: octave size");
    let mut gt = Vec::new();
    let mut wt = Vec::new();
    for (i, d) in oct[1..].iter().enumerate() {
        let f: Vec<&str> = d.split(',').collect();
        let o = &m.octave[i];
        assert_eq!(
            (o.r#type as u32, o.x1, o.x2),
            (f[0].parse().unwrap(), f[1].parse().unwrap(), f[2].parse().unwrap()),
            "{what}: degree {i}"
        );
        gt.push(o.tuning_log2);
        wt.push(hexf(f[3]));
    }
    // log2f (libm)
    compare(&format!("{what}: tunings"), &gt, &wt, 1e-6, 0.0);

    let map: Vec<i16> = line(lines, "map").split_whitespace().map(|x| x.parse().unwrap()).collect();
    assert_eq!(map, m.Pmapping.to_vec(), "{what}: mapping");

    let tl: Vec<String> = (0..m.octavesize as i32)
        .map(|i| match m.tuningtoline(i) {
            Some(s) if !s.is_empty() => s,
            _ => "-".to_string(),
        })
        .collect();
    let want_tl: Vec<String> = line(lines, "lines").split_whitespace().map(String::from).collect();
    assert_eq!(tl, want_tl, "{what}: tuning lines");

    let freq: Vec<f32> = (0..128).map(|n| m.getnotefreq(n as f32 / 12.0, 0)).collect();
    let mut freqks = Vec::new();
    for ks in [-13, 7] {
        for n in (30..100).step_by(7) {
            freqks.push(m.getnotefreq(n as f32 / 12.0, ks));
        }
    }
    // powf/log2f (libm), and -ffast-math may reassociate the sum of log2
    // terms in the reference: 2e-6 relative (0.0035 cent).
    compare(&format!("{what}: freq"), &freq, &hexes(line(lines, "freq")), 2e-6, 0.0);
    compare(&format!("{what}: freq ks"), &freqks, &hexes(line(lines, "freqks")), 2e-6, 0.0);
}

#[test]
fn microtonal_matches_cpp() {
    let text = fixture("microtonal.txt");
    let all = cases(&text);
    assert!(all.len() >= 24);
    let mut xml = XmlWrapper::new();
    for (id, (spec, lines)) in all.iter().enumerate() {
        let toks = parse_spec(spec);
        let mut m = Microtonal::new();
        let ret = apply(&mut m, &toks);
        assert_eq!(ret.to_string(), line(lines, "ret"), "{spec}: result");
        check_state(spec, &m, lines);

        xml.beginbranch_id("MICROTONAL", id as i32);
        m.add2_xml(&mut xml);
        xml.endbranch();
    }

    // The XML Rust writes is the XML the C++ writes (both normalised by one
    // parse and write, since mxml wraps long lines differently).
    let mut cpp = XmlWrapper::new();
    cpp.put_xml_data(&fixture("xml_microtonal.xml")).unwrap();
    let mut ours = XmlWrapper::new();
    ours.put_xml_data(&xml.get_xml_data()).unwrap();
    // "cents" is powf(2, tuning_log2) (libm): 1e-6 relative.
    xml_eq(&ours.get_xml_data(), &cpp.get_xml_data(), "xml_microtonal.xml", 1e-6);

    // Loading the C++ file gives what the C++ loads (getfromXML -> apply).
    let loaded = fixture("xml_microtonal_loaded.txt");
    let loaded = cases(&loaded);
    assert!(loaded.len() >= 15);
    for (id, lines) in &loaded {
        let i: i32 = id.parse().unwrap();
        let mut m = Microtonal::new();
        assert!(cpp.enterbranch_id("MICROTONAL", i));
        m.getfrom_xml(&mut cpp);
        cpp.exitbranch();
        check_state(&format!("loaded {i}"), &m, lines);
    }
}

#[test]
fn text_round_trip() {
    let mut m = Microtonal::new();
    assert_eq!(m.texttotunings("9/8\n5/4\n701.955\n2/1"), -1);
    // the port shows 12 degrees while microtonal mode is off
    assert_eq!(m.tunings_text().split('\n').count(), 12);
    m.Penabled = true;
    assert_eq!(m.tunings_text(), "9/8\n5/4\n701.955017\n2/1");
    m.texttomapping("0\nx\n2");
    assert_eq!(m.Pmapsize, 3);
    assert_eq!(m.mapping_text(), "0\nx\n2");
    let mut other = Microtonal::new();
    assert!(other != m);
    other.paste(&m);
    other.Pmapping = m.Pmapping;
    assert!(other == m);
}
