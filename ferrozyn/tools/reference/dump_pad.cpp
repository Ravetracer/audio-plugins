// dump_pad -- drives the original PADnoteParameters and PADnote through a
// script and writes what they produce, as the reference for the Rust port
// (engine/tests/pad_note.rs interprets the same script).
//
//   dump_pad cases.txt bankdir outdir
//
// Script: one op per line, '#' comments. A case starts with
// "case <name> <samplerate> <buffersize> <oscilsize>" (which builds a fresh
// PADnoteParameters) and ends with "end"; its outputs go to
// <outdir>/<name>.bin as little-endian f32/i32/u32 in op order.
//
//   xiz <file...>               load kit item 0's PAD_SYNTH_PARAMETERS of
//                               <bankdir>/<file>, write them with add2XML to
//                               <outdir>/<case>.xml.gz and reload them from there
//                               into fresh parameters (what the port loads)
//   set <field> <v>             a parameter (see setParam)
//   hmag <i> <v>                oscilgen->Phmag[i]
//   ctl <name> <v>              setpitchwheel / setmodwheel / setfiltercutoff
//                               / setfilterq (integer MIDI values)
//   profile                     -> 512 f32 profile, f32 bwadjust
//   nhr                         -> oscilsize/2 - 1 f32: getNhr(1 ..)
//   bw <P>                      -> f32 setPbandwidth(P)
//   spectrum <seed> <freq>      sprng(seed); the spectrum sampleGenerator
//                               makes for a sample at <freq>
//                               -> f32 sum, f32 sum of squares, f32 max,
//                                  every 7th bin
//   gen <seed> <stride>         sprng(seed); applyparameters on one thread
//                               -> i32 count; per sample i32 size,
//                                  f32 basefreq, f32 sum of squares,
//                                  size/stride f32 values smp[j*stride],
//                                  5 f32 smp[size..size+5];
//                                  u32 prng state after
//   genmt <seed> <stride>       the same with hardware_concurrency() threads,
//                               as zynaddsubfx loads an instrument
//   synth <count> <log2size> <basefreq0>
//                               installs <count> deterministic tables
//                               (sums of sines with whole periods) and
//                               deletes the rest
//   note <seed> <vel> <log2freq> <interp> <cpm> <blocks> <release_at>
//                               sprng(seed); a PADnote (SynthParams seed =
//                               seed); <blocks> blocks of noteout, each
//                               followed by a time tick; releasekey before
//                               block <release_at> (-1: never)
//   note ... <legato_at> <log2freq> <kind>
//                               as above, and before block <legato_at> a
//                               legato change to <log2freq>: kind 0 is
//                               legatonote(vel, -, log2freq, false, seed + 1)
//                               as the Part sends it, kind 1 setPitch()
//                               -> u32 prng after the constructor, then
//                                  per block bs f32 left, bs f32 right,
//                                  i32 finished
//
// With DUMP_PAD_TRACE set, "note" also prints the note's state after every
// block to stderr (frequency, positions, amplitudes, punch), in hex floats.
#include <cmath>
#include <complex>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>
#include <sstream>
#include <fstream>
#include <iostream>
#include <memory>

#include "Misc/Util.h"
#include "Misc/XMLwrapper.h"
#include "Misc/Allocator.h"
#include "Misc/Time.h"
#include "DSP/FFTwrapper.h"
#include "globals.h"
#include "Misc/MiddleWare.h"
#include "Params/Controller.h"
#include "Params/EnvelopeParams.h"
#include "Params/LFOParams.h"
#include "Params/FilterParams.h"
#define private public
#include "Params/PADnoteParameters.h"
#include "Synth/OscilGen.h"
#include "Synth/PADnote.h"
#undef private
#include "Synth/Resonance.h"

using namespace zyn;

zyn::MiddleWare *middleware = nullptr;

static FILE *out = nullptr;

static void wf(float v) { fwrite(&v, 4, 1, out); }
static void wi(int32_t v) { fwrite(&v, 4, 1, out); }
static void wu(uint32_t v) { fwrite(&v, 4, 1, out); }

static void setParam(PADnoteParameters &p, const std::string &f, const std::string &sv)
{
    const int v = atoi(sv.c_str());
#define S(name, x) if(f == name) { p.x = v; return; }
    if(f == "Pmode") { p.Pmode = (PADnoteParameters::pad_mode)v; return; }
    S("base_type", Php.base.type) S("base_par1", Php.base.par1)
    S("freqmult", Php.freqmult) S("mod_par1", Php.modulator.par1)
    S("mod_freq", Php.modulator.freq) S("width", Php.width)
    S("amp_type", Php.amp.type) S("amp_mode", Php.amp.mode)
    S("amp_par1", Php.amp.par1) S("amp_par2", Php.amp.par2)
    S("autoscale", Php.autoscale) S("onehalf", Php.onehalf)
    S("Pbandwidth", Pbandwidth) S("Pbwscale", Pbwscale)
    S("hrpos_type", Phrpos.type) S("hrpos_par1", Phrpos.par1)
    S("hrpos_par2", Phrpos.par2) S("hrpos_par3", Phrpos.par3)
    S("q_samplesize", Pquality.samplesize) S("q_basenote", Pquality.basenote)
    S("q_oct", Pquality.oct) S("q_smpoct", Pquality.smpoct)
    S("PStereo", PStereo) S("Pfixedfreq", Pfixedfreq) S("PfixedfreqET", PfixedfreqET)
    S("PBendAdjust", PBendAdjust) S("POffsetHz", POffsetHz) S("PDetune", PDetune)
    S("PCoarseDetune", PCoarseDetune) S("PDetuneType", PDetuneType)
    S("PPanning", PPanning) S("PVolume", PVolume)
    S("PAmpVelocityScaleFunction", PAmpVelocityScaleFunction)
    S("Fadein_adjustment", Fadein_adjustment) S("PPunchStrength", PPunchStrength)
    S("PPunchTime", PPunchTime) S("PPunchStretch", PPunchStretch)
    S("PPunchVelocitySensing", PPunchVelocitySensing)
    S("PFilterVelocityScale", PFilterVelocityScale)
    S("PFilterVelocityScaleFunction", PFilterVelocityScaleFunction)
    S("res_enabled", resonance->Penabled)
    S("osc_basefunc", oscilgen->Pcurrentbasefunc)
    S("osc_basefuncpar", oscilgen->Pbasefuncpar)
    S("osc_rand", oscilgen->Prand)
    S("osc_filtertype", oscilgen->Pfiltertype)
    S("osc_filterpar1", oscilgen->Pfilterpar1)
    S("osc_adaptive", oscilgen->Padaptiveharmonics)
#undef S
    if(f == "filter_type") { p.GlobalFilter->Ptype = v; return; }
    if(f == "amp_R_dt") { p.AmpEnvelope->R_dt = atof(sv.c_str()); return; }
    if(f == "amp_A_dt") { p.AmpEnvelope->A_dt = atof(sv.c_str()); return; }
    if(f == "freqlfo_intensity") { p.FreqLfo->Pintensity = v; return; }
    if(f == "freqlfo_freq") { p.FreqLfo->freq = atof(sv.c_str()); return; }
    fprintf(stderr, "unknown field %s\n", f.c_str());
    exit(1);
}

static void installSynth(PADnoteParameters &p, int count, int log2size, float basefreq0)
{
    const int size = 1 << log2size;
    for(int k = 0; k < PAD_MAX_SAMPLES; ++k)
        p.deletesample(k);
    for(int k = 0; k < count; ++k) {
        float *smp = new float[size + 5];
        const int c1 = 3 + k, c2 = 17 + 2 * k;
        for(int i = 0; i < size; ++i) {
            const float w1 = 6.2831855f * (float)(i * c1 % size) / (float)size;
            const float w2 = 6.2831855f * (float)(i * c2 % size) / (float)size;
            smp[i] = sinf(w1) * 0.6f + sinf(w2) * 0.3f;
        }
        for(int i = 0; i < 5; ++i)
            smp[size + i] = smp[i];
        p.sample[k].smp = smp;
        p.sample[k].size = size;
        p.sample[k].basefreq = basefreq0 * (float)(k + 1);
    }
}

int main(int argc, char **argv)
{
    if(argc < 4) {
        fprintf(stderr, "usage: dump_pad cases.txt bankdir outdir\n");
        return 1;
    }
    std::ifstream in(argv[1]);
    const std::string bankdir = argv[2];
    const std::string outdir = argv[3];

    std::unique_ptr<SYNTH_T> synth;
    std::unique_ptr<FFTwrapper> fft;
    std::unique_ptr<AbsTime> time;
    std::unique_ptr<Controller> ctl;
    std::unique_ptr<PADnoteParameters> pars;
    AllocatorClass memory;
    std::string casename;

    std::string line;
    while(std::getline(in, line)) {
        std::istringstream ls(line);
        std::string op;
        if(!(ls >> op) || op[0] == '#')
            continue;
        if(op == "case") {
            std::string name;
            int sr, bs, os;
            ls >> name >> sr >> bs >> os;
            casename = name;
            synth.reset(new SYNTH_T);
            synth->samplerate = sr;
            synth->buffersize = bs;
            synth->oscilsize = os;
            synth->alias(false);
            fft.reset(new FFTwrapper(os));
            time.reset(new AbsTime(*synth));
            ctl.reset(new Controller(*synth, time.get()));
            sprng(0x1234);
            pars.reset(new PADnoteParameters(*synth, fft.get(), time.get()));
            out = fopen((outdir + "/" + name + ".bin").c_str(), "wb");
            if(!out) {
                perror(name.c_str());
                return 1;
            }
        }
        else if(op == "end") {
            fclose(out);
            out = nullptr;
            pars.reset();
        }
        else if(op == "xiz") {
            std::string file;
            std::getline(ls >> std::ws, file);
            XMLwrapper xml;
            if(xml.loadXMLfile(bankdir + "/" + file) < 0) {
                fprintf(stderr, "cannot load %s\n", file.c_str());
                return 1;
            }
            if(!xml.enterbranch("INSTRUMENT") || !xml.enterbranch("INSTRUMENT_KIT")
               || !xml.enterbranch("INSTRUMENT_KIT_ITEM", 0)
               || !xml.enterbranch("PAD_SYNTH_PARAMETERS")) {
                fprintf(stderr, "no PAD parameters in %s\n", file.c_str());
                return 1;
            }
            pars->getfromXML(xml);
            // Write what was read, so the port loads the same parameters
            // without the bank; then reload from that file here too.
            XMLwrapper w;
            w.beginbranch("PAD_SYNTH_PARAMETERS");
            pars->add2XML(w);
            w.endbranch();
            const std::string xmlpath = outdir + "/" + casename + ".xml.gz";
            w.saveXMLfile(xmlpath, 9);
            sprng(0x1234);
            pars.reset(new PADnoteParameters(*synth, fft.get(), time.get()));
            XMLwrapper r;
            if(r.loadXMLfile(xmlpath) < 0 || !r.enterbranch("PAD_SYNTH_PARAMETERS")) {
                fprintf(stderr, "cannot reload %s\n", xmlpath.c_str());
                return 1;
            }
            pars->getfromXML(r);
        }
        else if(op == "set") {
            std::string f, v;
            ls >> f >> v;
            setParam(*pars, f, v);
        }
        else if(op == "hmag") {
            int i, v;
            ls >> i >> v;
            pars->oscilgen->Phmag[i] = v;
        }
        else if(op == "ctl") {
            std::string n;
            int v;
            ls >> n >> v;
            if(n == "pitchwheel") ctl->setpitchwheel(v);
            else if(n == "modwheel") ctl->setmodwheel(v);
            else if(n == "filtercutoff") ctl->setfiltercutoff(v);
            else if(n == "filterq") ctl->setfilterq(v);
            else { fprintf(stderr, "unknown ctl %s\n", n.c_str()); return 1; }
        }
        else if(op == "profile") {
            float prof[512];
            float bw = pars->getprofile(prof, 512);
            for(int i = 0; i < 512; ++i)
                wf(prof[i]);
            wf(bw);
        }
        else if(op == "nhr") {
            for(int i = 1; i < synth->oscilsize / 2; ++i)
                wf(pars->getNhr(i));
        }
        else if(op == "bw") {
            int p;
            ls >> p;
            const int old = pars->Pbandwidth;
            wf(pars->setPbandwidth(p));
            pars->Pbandwidth = old;
        }
        else if(op == "spectrum") {
            uint32_t seed;
            float freq;
            ls >> seed >> freq;
            sprng(seed);
            const int samplesize = 1 << (pars->Pquality.samplesize + 14);
            const int spectrumsize = samplesize / 2;
            float profile[512];
            const float bwadjust = pars->getprofile(profile, 512);
            std::vector<float> spectrum(spectrumsize);
            if(pars->oscilgen->needPrepare())
                pars->oscilgen->prepare();
            if(pars->Pmode == PADnoteParameters::pad_mode::bandwidth)
                pars->generatespectrum_bandwidthMode(spectrum.data(), spectrumsize,
                                                     freq, profile, 512, bwadjust);
            else
                pars->generatespectrum_otherModes(spectrum.data(), spectrumsize, freq);
            double sum = 0, sumsq = 0;
            float mx = 0;
            for(int i = 0; i < spectrumsize; ++i) {
                sum += spectrum[i];
                sumsq += (double)spectrum[i] * spectrum[i];
                if(spectrum[i] > mx)
                    mx = spectrum[i];
            }
            wf(sum);
            wf(sumsq);
            wf(mx);
            for(int i = 0; i < spectrumsize; i += 7)
                wf(spectrum[i]);
        }
        else if(op == "gen" || op == "genmt") {
            uint32_t seed;
            int stride;
            ls >> seed >> stride;
            sprng(seed);
            // one thread: the reference's only deterministic order ("genmt"
            // uses as many threads as zynaddsubfx does, to show that it is
            // not deterministic)
            pars->applyparameters([]{return false;}, op == "gen" ? 1 : 0);
            int count = 0;
            while(count < PAD_MAX_SAMPLES && pars->sample[count].smp)
                ++count;
            wi(count);
            for(int n = 0; n < count; ++n) {
                const auto &s = pars->sample[n];
                wi(s.size);
                wf(s.basefreq);
                double sumsq = 0;
                for(int i = 0; i < s.size; ++i)
                    sumsq += (double)s.smp[i] * s.smp[i];
                wf(sumsq);
                for(int j = 0; j < s.size / stride; ++j)
                    wf(s.smp[j * stride]);
                for(int i = 0; i < 5; ++i)
                    wf(s.smp[s.size + i]);
            }
            wu(prng_state);
        }
        else if(op == "synth") {
            int count, log2size;
            float basefreq0;
            ls >> count >> log2size >> basefreq0;
            installSynth(*pars, count, log2size, basefreq0);
        }
        else if(op == "note") {
            uint32_t seed;
            float vel, log2freq;
            int interp, cpm, blocks, release_at;
            ls >> seed >> vel >> log2freq >> interp >> cpm >> blocks >> release_at;
            int legato_at = -1, legato_kind = 0;
            float legato_log2freq = 0;
            ls >> legato_at >> legato_log2freq >> legato_kind;
            sprng(seed);
            SynthParams sp{memory, *ctl, *synth, *time, vel, nullptr, log2freq, false, seed};
            PADnote *note = new PADnote(pars.get(), sp, interp, nullptr, nullptr, cpm != 0);
            wu(prng_state);
            const int bs = synth->buffersize;
            std::vector<float> l(bs), r(bs);
            for(int b = 0; b < blocks; ++b) {
                if(b == release_at)
                    note->releasekey();
                if(b == legato_at) {
                    if(legato_kind == 1)
                        note->setPitch(legato_log2freq);
                    else
                        note->legatonote(LegatoParams{vel, nullptr, legato_log2freq,
                                                      false, seed + 1});
                }
                note->noteout(l.data(), r.data());
                for(int i = 0; i < bs; ++i)
                    wf(l[i]);
                for(int i = 0; i < bs; ++i)
                    wf(r[i]);
                wi(note->finished() ? 1 : 0);
                if(getenv("DUMP_PAD_TRACE")) {
                    auto &g = note->NoteGlobalPar;
                    fprintf(stderr, "T %d rf=%a pl=%d pr=%d lo=%a old=%a new=%a vol=%a pan=%a det=%a bend=%a off=%a pt=%a pdt=%a pin=%a fa=%a l0=%a l5=%a\n",
                            b, note->realfreq, note->poshi_l, note->poshi_r, note->poslo,
                            note->globaloldamplitude, note->globalnewamplitude, g.Volume, g.Panning,
                            g.Detune, note->BendAdjust, note->OffsetHz, g.Punch.t, g.Punch.dt,
                            g.Punch.initialvalue, g.Fadein_adjustment, l[0], l[5]);
                }
                (*time)++;
            }
            delete note;
        }
        else {
            fprintf(stderr, "unknown op %s\n", op.c_str());
            return 1;
        }
    }
    return 0;
}
