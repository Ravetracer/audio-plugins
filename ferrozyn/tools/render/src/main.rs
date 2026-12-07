//! ferrozyn-render -- renders notes through the Ferrozyn engine.
//!
//! The counterpart of `tools/reference/zynrender.cpp`, with the same
//! command line and the same event quantisation, so the two can be compared
//! render for render.
//!
//!   ferrozyn-render out.wav [--xiz file | --xmz file] [--rate 48000] [--buffer 256]
//!                   [--oscil 1024] [--seconds 4] [--seed N]
//!                   [--note key,vel,on_s,off_s]... [--midi t_s,status,d1,d2]...
//!                   [--osc t_s,path,type,value]...
//!                   [--host N] [--plugin-load] [--save-xml out.xml]
//!
//! `--midi` sends a raw MIDI message (status in hex, e.g. 0xB0) the way
//! Zyn's plugin does. `--host N` renders in host blocks of N frames through
//! `GetAudioOutSamples`, splitting each block at its events like the
//! plugin; without it every event lands at the start of a `--buffer` block
//! and `AudioOut` is called directly. `--plugin-load` builds the master from
//! `--xmz` exactly as the plugin sets its state (defaults, `putalldata`,
//! `applyparameters`, `initialize_rt`), without reseeding the generator, so
//! the plugin's output can be checked against this one sample for sample.
//! `--osc` writes a parameter through its port path (`Master::set_port`),
//! as zynrender does through Zyn's port tree; `type` is `i`, `f`, `T`,
//! `F`, `s`, `S` (an option by name; the value is ignored for `T`/`F`) or
//! `-` (no argument, for an action such as `automate/clear`).
//! `--program t,part,file[,name]` loads an instrument into a part as a
//! program change does (`Master::build_part`, `swap_part`).

use ferrozyn_engine::globals::SynthT;
use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::ports::Value;
use ferrozyn_engine::misc::part::Part;
use ferrozyn_engine::util::{PrngState, with_prng};
use std::io::Write;
use std::path::PathBuf;
use std::process::exit;

enum Msg {
    Midi([u8; 3]),
    Osc(String, Value),
    /// MiddleWare's `setprogram`: part, instrument file, slot name.
    Program(usize, String, String, u32),
}

struct Event {
    sample: i64,
    msg: Msg,
}

fn apply(master: &mut Master, m: &Msg) {
    match m {
        Msg::Midi(m) => dispatch(master, *m),
        Msg::Osc(path, v) => {
            if !master.set_port(path, v.clone()) {
                eprintln!("no port {path}");
            }
        }
        Msg::Program(npart, file, name, seed) => {
            // `Master::build_part` step by step, seeded before the PADsynth
            // wavetables as zynrender does (and as for --xiz).
            let mut prng = master.prng;
            let mut p = with_prng(&mut prng, || {
                let mut p = Part::new(&master.synth);
                p.partno = (*npart % 16) as u8;
                p.Prcvchn = (*npart % 16) as u8;
                let _ = p.load_xml_instrument(&master.synth, std::path::Path::new(file));
                p
            });
            let mut seeded = PrngState(*seed);
            with_prng(&mut seeded, || p.applyparameters());
            // The swap creates the part's effects from where that left off.
            master.prng = seeded;
            master.swap_part(*npart, &mut p, name);
            // The draws a load makes are not reproduced (as for --xiz);
            // zynrender reseeds here too.
            master.prng = PrngState(*seed);
        }
    }
}

/// The MIDI dispatch of Zyn's plugin (`ZynAddSubFX::run`).
fn dispatch(master: &mut Master, m: [u8; 3]) {
    use ferrozyn_engine::globals::midi_controllers::*;
    let chan = m[0] & 0x0F;
    match m[0] & 0xF0 {
        0x80 => master.note_off(chan, m[1]),
        0x90 => master.note_on(chan, m[1], m[2]),
        0xA0 => master.polyphonic_aftertouch(chan, m[1], m[2]),
        0xB0 => {
            let control = m[1] as i32;
            if control != C_BANKSELECTMSB && control != C_BANKSELECTLSB {
                master.set_controller(chan, control, m[2] as i32);
            }
        }
        0xE0 => {
            let value = (((m[2] as i32) << 7) | m[1] as i32) - 8192;
            master.set_controller(chan, C_PITCHWHEEL, value);
        }
        _ => {}
    }
}

fn usage() -> ! {
    eprintln!(
        "usage: ferrozyn-render out.wav [--xiz f | --xmz f] [--rate N] [--buffer N]\n\
         \x20                      [--oscil N] [--seconds S] [--seed N]\n\
         \x20                      [--note key,vel,on_s,off_s]..."
    );
    exit(2);
}

fn write_wav(path: &str, l: &[f32], r: &[f32], rate: u32) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let frames = l.len() as u32;
    let bytes = frames * 2 * 4;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + bytes).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&3u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&(rate * 8).to_le_bytes())?;
    f.write_all(&8u16.to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&bytes.to_le_bytes())?;
    for i in 0..l.len() {
        f.write_all(&l[i].to_le_bytes())?;
        f.write_all(&r[i].to_le_bytes())?;
    }
    f.flush()
}

fn parse_u32(s: &str) -> u32 {
    let r = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16)
    } else {
        s.parse()
    };
    r.unwrap_or_else(|_| usage())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    let out = args[1].clone();
    let mut xiz: Option<PathBuf> = None;
    let mut xmz: Option<PathBuf> = None;
    let mut rate = 48000u32;
    let mut buffer = 256usize;
    let mut oscil = 1024usize;
    let mut seconds = 4.0f64;
    let mut seed = 0x1234u32;
    let mut notes: Vec<[f64; 4]> = Vec::new();
    let mut midi: Vec<(f64, [u8; 3])> = Vec::new();
    let mut osc: Vec<(f64, String, Value)> = Vec::new();
    let mut host = 0usize;
    let mut plugin_load = false;
    let mut save_xml: Option<String> = None;
    let mut programs: Vec<(f64, usize, String, String)> = Vec::new();

    let mut i = 2;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| usage())
        };
        match a {
            "--xiz" => xiz = Some(next().into()),
            "--xmz" => xmz = Some(next().into()),
            "--rate" => rate = parse_u32(&next()),
            "--buffer" => buffer = parse_u32(&next()) as usize,
            "--oscil" => oscil = parse_u32(&next()) as usize,
            "--seconds" => seconds = next().parse().unwrap_or_else(|_| usage()),
            "--seed" => seed = parse_u32(&next()),
            "--note" => {
                let v: Vec<f64> = next().split(',').map(|x| x.parse().unwrap_or_else(|_| usage())).collect();
                if v.len() != 4 {
                    usage();
                }
                notes.push([v[0], v[1], v[2], v[3]]);
            }
            "--midi" => {
                let a = next();
                let v: Vec<&str> = a.split(',').collect();
                if v.len() != 4 {
                    usage();
                }
                let t: f64 = v[0].parse().unwrap_or_else(|_| usage());
                let b = |x: &str| parse_u32(x) as u8;
                midi.push((t, [b(v[1]), b(v[2]), b(v[3])]));
            }
            "--osc" => {
                let a = next();
                let v: Vec<&str> = a.splitn(4, ',').collect();
                if v.len() < 3 {
                    usage();
                }
                let t: f64 = v[0].parse().unwrap_or_else(|_| usage());
                let val = v.get(3).copied().unwrap_or("");
                let value = match v[2] {
                    "i" => Value::I(val.parse().unwrap_or_else(|_| usage())),
                    "f" => Value::F(val.parse().unwrap_or_else(|_| usage())),
                    "T" => Value::T(true),
                    "F" => Value::T(false),
                    "s" | "S" => Value::S(val.to_string()),
                    // A message with no argument, for the action ports
                    // (`automate/clear`), which ignore a value.
                    "-" => Value::I(0),
                    _ => usage(),
                };
                osc.push((t, v[1].to_string(), value));
            }
            "--program" => {
                // t_s,part,file[,name]
                let a = next();
                let v: Vec<&str> = a.splitn(4, ',').collect();
                if v.len() < 3 {
                    usage();
                }
                let t: f64 = v[0].parse().unwrap_or_else(|_| usage());
                let part: usize = v[1].parse().unwrap_or_else(|_| usage());
                programs.push((t, part, v[2].to_string(), v.get(3).copied().unwrap_or("").to_string()));
            }
            "--host" => host = parse_u32(&next()) as usize,
            "--plugin-load" => plugin_load = true,
            "--save-xml" => save_xml = Some(next()),
            _ => usage(),
        }
        i += 1;
    }
    if notes.is_empty() {
        notes.push([60.0, 100.0, 0.0, 1.0]);
    }

    let synth = SynthT::new(rate, buffer, oscil);
    let mut master = Master::new(synth);
    if !plugin_load {
        master.prng = PrngState(seed);
    }

    if plugin_load {
        let Some(path) = &xmz else { usage() };
        let data = std::fs::read(path).unwrap_or_else(|e| {
            eprintln!("cannot read {}: {e}", path.display());
            exit(1);
        });
        master.defaults();
        if let Err(e) = master.put_all_data(&data) {
            eprintln!("cannot load {}: {e}", path.display());
            exit(1);
        }
        master.applyparameters();
        master.initialize_rt();
    } else if let Some(path) = &xmz {
        // loadXML, which ends with initialize_rt
        if let Err(e) = master.load_xml(path) {
            eprintln!("cannot load {}: {e}", path.display());
            exit(1);
        }
        // Seed before the PADsynth wavetables are built and before the
        // effects are created, as zynrender does.
        master.prng = PrngState(seed);
        master.applyparameters();
        master.prng = PrngState(seed);
        master.initialize_rt();
    } else if let Some(path) = &xiz {
        if let Err(e) = master.load_instrument_only(0, path) {
            eprintln!("cannot load {}: {e}", path.display());
            exit(1);
        }
        // Seed before the PADsynth wavetables are built and before the
        // effects are created, as zynrender does: both draw from the
        // generator, and the draws made while loading are not reproduced.
        master.prng = PrngState(seed);
        master.applyparameters_part(0);
        master.prng = PrngState(seed);
        master.initialize_part_rt(0);
    }

    if let Some(path) = &save_xml {
        // What Zyn's getalldata writes for the loaded project, then stop.
        std::fs::write(path, master.get_all_data()).unwrap_or_else(|e| {
            eprintln!("cannot write {path}: {e}");
            exit(1);
        });
        return;
    }

    let mut events: Vec<Event> = Vec::new();
    for n in &notes {
        events.push(Event { sample: (n[2] * rate as f64) as i64, msg: Msg::Midi([0x90, n[0] as u8, n[1] as u8]) });
        events.push(Event { sample: (n[3] * rate as f64) as i64, msg: Msg::Midi([0x80, n[0] as u8, 0]) });
    }
    for (t, m) in &midi {
        events.push(Event { sample: (t * rate as f64) as i64, msg: Msg::Midi(*m) });
    }
    for (t, path, v) in &osc {
        events.push(Event { sample: (t * rate as f64) as i64, msg: Msg::Osc(path.clone(), v.clone()) });
    }
    for (t, part, file, name) in &programs {
        events.push(Event { sample: (t * rate as f64) as i64, msg: Msg::Program(*part, file.clone(), name.clone(), seed) });
    }
    events.sort_by_key(|e| e.sample);

    // Re-seed after construction and loading, as zynrender does.
    if !plugin_load {
        master.prng = PrngState(seed);
    }

    let total = (seconds * rate as f64) as i64;
    let mut l = Vec::with_capacity(total as usize + buffer);
    let mut r = Vec::with_capacity(total as usize + buffer);
    let mut bl = vec![0.0f32; buffer];
    let mut br = vec![0.0f32; buffer];
    let mut ev = 0;
    let mut pos = 0i64;
    if host > 0 {
        l.resize(total as usize + host, 0.0);
        r.resize(total as usize + host, 0.0);
        while pos < total {
            let base = pos as usize;
            let mut frames_offset = 0usize;
            while ev < events.len() && events[ev].sample < pos + host as i64 {
                let frame = (events[ev].sample - pos).max(0) as usize;
                if frame > frames_offset {
                    master.get_audio_out_samples(
                        &mut l[base + frames_offset..base + frame],
                        &mut r[base + frames_offset..base + frame],
                        None,
                    );
                    frames_offset = frame;
                }
                apply(&mut master, &events[ev].msg);
                ev += 1;
            }
            master.get_audio_out_samples(
                &mut l[base + frames_offset..base + host],
                &mut r[base + frames_offset..base + host],
                None,
            );
            pos += host as i64;
        }
    } else {
        while pos < total {
            while ev < events.len() && events[ev].sample < pos + buffer as i64 {
                apply(&mut master, &events[ev].msg);
                ev += 1;
            }
            master.audio_out(&mut bl, &mut br);
            l.extend_from_slice(&bl);
            r.extend_from_slice(&br);
            pos += buffer as i64;
        }
    }
    l.truncate(total as usize);
    r.truncate(total as usize);

    if let Err(e) = write_wav(&out, &l, &r, rate) {
        eprintln!("cannot write {out}: {e}");
        exit(1);
    }
}
