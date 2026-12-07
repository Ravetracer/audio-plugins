// dump_oscil -- drives the original OscilGen, Resonance and waveShapeSmps
// through a script and writes what they produce, as the reference for the
// Rust port (engine/tests/oscil.rs interprets the same script).
//
//   dump_oscil cases.txt outdir
//
// Script: one op per line, '#' comments. A case starts with
// "case <name> <oscilsize> <samplerate>" and ends with "end"; its outputs go
// to <outdir>/<name>.bin as little-endian f32/i32/u32 in op order.
//
//   pad                         ADvsPAD = true; defaults()
//   defaults                    defaults()
//   set <field> <v>             a scalar parameter
//   hmag <i> <v> / hphase <i> <v>
//   prepare                     -> oscilFFTfreqs[0..N/2] as re,im f32
//   needprepare                 -> i32
//   get <freq> <res> <seed> <prng>
//                               newrandseed(seed); sprng(prng); get()
//                               -> i32 outpos, N f32, u32 prng state after
//   spectrum <what>             -> N/2 f32
//   basefunc                    -> N f32 (getcurrentbasefunction)
//   useasbase / convert2sine
//   params                      -> i32 per parameter (see dumpParams)
//   xml <file> / xmlload <file> add2XML into <outdir>/<file>, getfromXML from it
//   res <field> <v>             a Resonance parameter
//   respattern <k>              Prespoints[i] = ((i * 7 + k) * 13) % 128
//   respoint <i> <v>
//   ressmooth / resinterp <type> / resrandomize <type> <prng> (-> u32 prng)
//   resparams                   -> i32 per parameter, points
//   resresponse                 -> 64 f32: getfreqresponse(10 + 5 i^2)
//   resfreqs                    -> 5 f32: center, octaves, freqx(0), freqx(.5), freqpos(1000)
//   resapply <n> <freq>         -> N/2 re,im f32 from bins (1, 0.5)
//   resxml <file> / resxmlload <file>
//   ws <type> <drive> <offset> <funcpar>
//                               -> 256 f32 from x_i = (i - 128) / 80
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
#include "Misc/WaveShapeSmps.h"
#include "DSP/FFTwrapper.h"
#include "globals.h"
#include "Misc/MiddleWare.h"
#define private public
#include "Synth/OscilGen.h"
#undef private
#include "Synth/Resonance.h"

using namespace zyn;

zyn::MiddleWare *middleware = nullptr;

static FILE *out = nullptr;

static void wf(float v) { fwrite(&v, 4, 1, out); }
static void wi(int32_t v) { fwrite(&v, 4, 1, out); }
static void wu(uint32_t v) { fwrite(&v, 4, 1, out); }

static void setParam(OscilGen &o, const std::string &f, int v)
{
#define S(x) if(f == #x) { o.x = v; return; }
    S(Phmagtype) S(Pcurrentbasefunc) S(Pbasefuncpar) S(Pbasefuncmodulation)
    S(Pbasefuncmodulationpar1) S(Pbasefuncmodulationpar2) S(Pbasefuncmodulationpar3)
    S(Pwaveshaping) S(Pwaveshapingfunction) S(Pfiltertype) S(Pfilterpar1)
    S(Pfilterpar2) S(Pfilterbeforews) S(Psatype) S(Psapar) S(Pharmonicshift)
    S(Pharmonicshiftfirst) S(Pmodulation) S(Pmodulationpar1) S(Pmodulationpar2)
    S(Pmodulationpar3) S(Prand) S(Pamprandpower) S(Pamprandtype)
    S(Padaptiveharmonics) S(Padaptiveharmonicsbasefreq)
    S(Padaptiveharmonicspower) S(Padaptiveharmonicspar) S(ADvsPAD)
#undef S
    fprintf(stderr, "unknown field %s\n", f.c_str());
    exit(1);
}

static void dumpParams(OscilGen &o)
{
    for(int i = 0; i < MAX_AD_HARMONICS; ++i) wi(o.Phmag[i]);
    for(int i = 0; i < MAX_AD_HARMONICS; ++i) wi(o.Phphase[i]);
    wi(o.Phmagtype); wi(o.Pcurrentbasefunc); wi(o.Pbasefuncpar);
    wi(o.Pbasefuncmodulation); wi(o.Pbasefuncmodulationpar1);
    wi(o.Pbasefuncmodulationpar2); wi(o.Pbasefuncmodulationpar3);
    wi(o.Pwaveshaping); wi(o.Pwaveshapingfunction); wi(o.Pfiltertype);
    wi(o.Pfilterpar1); wi(o.Pfilterpar2); wi(o.Pfilterbeforews); wi(o.Psatype);
    wi(o.Psapar); wi(o.Pharmonicshift); wi(o.Pharmonicshiftfirst);
    wi(o.Pmodulation); wi(o.Pmodulationpar1); wi(o.Pmodulationpar2);
    wi(o.Pmodulationpar3); wi(o.Prand); wi(o.Pamprandpower); wi(o.Pamprandtype);
    wi(o.Padaptiveharmonics); wi(o.Padaptiveharmonicsbasefreq);
    wi(o.Padaptiveharmonicspower); wi(o.Padaptiveharmonicspar); wi(o.ADvsPAD);
}

static void setRes(Resonance &r, const std::string &f, float v)
{
    if(f == "Penabled") r.Penabled = v != 0;
    else if(f == "PmaxdB") r.PmaxdB = (int)v;
    else if(f == "Pcenterfreq") r.Pcenterfreq = (int)v;
    else if(f == "Poctavesfreq") r.Poctavesfreq = (int)v;
    else if(f == "Pprotectthefundamental") r.Pprotectthefundamental = v != 0;
    else if(f == "ctlcenter") r.ctlcenter = v;
    else if(f == "ctlbw") r.ctlbw = v;
    else { fprintf(stderr, "unknown res field %s\n", f.c_str()); exit(1); }
}

int main(int argc, char **argv)
{
    if(argc < 3) {
        fprintf(stderr, "usage: dump_oscil cases.txt outdir\n");
        return 2;
    }
    const std::string outdir = argv[2];
    std::ifstream in(argv[1]);
    std::string line;

    std::unique_ptr<SYNTH_T> synth;
    std::unique_ptr<FFTwrapper> fft;
    std::unique_ptr<Resonance> res;
    std::unique_ptr<OscilGen> o;
    int N = 0;

    while(std::getline(in, line)) {
        auto hash = line.find('#');
        if(hash != std::string::npos)
            line = line.substr(0, hash);
        std::istringstream ss(line);
        std::string op;
        if(!(ss >> op))
            continue;

        if(op == "case") {
            std::string name; int osz, sr;
            ss >> name >> osz >> sr;
            synth.reset(new SYNTH_T);
            synth->oscilsize = osz;
            synth->samplerate = sr;
            synth->alias(false);
            N = osz;
            fft.reset(new FFTwrapper(osz));
            res.reset(new Resonance());
            sprng(0x1234);
            o.reset(new OscilGen(*synth, fft.get(), res.get()));
            out = fopen((outdir + "/" + name + ".bin").c_str(), "wb");
            if(!out) { perror(name.c_str()); return 1; }
        } else if(op == "end") {
            fclose(out);
            out = nullptr;
            o.reset(); res.reset(); fft.reset(); synth.reset();
        } else if(op == "pad") {
            o->ADvsPAD = true;
            o->defaults();
        } else if(op == "defaults") {
            o->defaults();
        } else if(op == "set") {
            std::string f; int v; ss >> f >> v;
            setParam(*o, f, v);
        } else if(op == "hmag") {
            int i, v; ss >> i >> v; o->Phmag[i] = v;
        } else if(op == "hphase") {
            int i, v; ss >> i >> v; o->Phphase[i] = v;
        } else if(op == "prepare") {
            o->prepare();
            for(int i = 0; i < N / 2; ++i) {
                wf(o->myBuffers().oscilFFTfreqs[i].real());
                wf(o->myBuffers().oscilFFTfreqs[i].imag());
            }
        } else if(op == "needprepare") {
            wi(o->needPrepare() ? 1 : 0);
        } else if(op == "get") {
            float freq; int r; unsigned seed, st;
            ss >> freq >> r >> seed >> st;
            std::vector<float> smps(N, 0.0f);
            o->newrandseed(seed);
            sprng(st);
            short pos = o->get(smps.data(), freq, r);
            wi(pos);
            for(int i = 0; i < N; ++i) wf(smps[i]);
            wu(prng_state);
        } else if(op == "spectrum") {
            int what; ss >> what;
            std::vector<float> spc(N / 2, 0.0f);
            o->getspectrum(N / 2, spc.data(), what);
            for(float v : spc) wf(v);
        } else if(op == "basefunc") {
            FFTsampleBuffer smps = fft->allocSampleBuf();
            memset(smps.data, 0, N * sizeof(float));
            o->getcurrentbasefunction(smps);
            for(int i = 0; i < N; ++i) wf(smps[i]);
            delete[] smps.data;
        } else if(op == "useasbase") {
            o->useasbase();
        } else if(op == "convert2sine") {
            o->convert2sine();
        } else if(op == "params") {
            dumpParams(*o);
        } else if(op == "xml" || op == "resxml") {
            std::string f; ss >> f;
            XMLwrapper xml;
            if(op == "xml") {
                xml.beginbranch("OSCIL");
                o->add2XML(xml);
            } else {
                xml.beginbranch("RESONANCE");
                res->add2XML(xml);
            }
            xml.endbranch();
            xml.saveXMLfile(outdir + "/" + f, 0);
        } else if(op == "xmlload" || op == "resxmlload") {
            std::string f; ss >> f;
            XMLwrapper xml;
            if(xml.loadXMLfile(outdir + "/" + f) < 0) {
                fprintf(stderr, "cannot load %s\n", f.c_str());
                return 1;
            }
            if(op == "xmlload") {
                xml.enterbranch("OSCIL");
                o->getfromXML(xml);
            } else {
                xml.enterbranch("RESONANCE");
                res->getfromXML(xml);
            }
            xml.exitbranch();
        } else if(op == "res") {
            std::string f; float v; ss >> f >> v;
            setRes(*res, f, v);
        } else if(op == "respattern") {
            int k; ss >> k;
            for(int i = 0; i < N_RES_POINTS; ++i)
                res->Prespoints[i] = ((i * 7 + k) * 13) % 128;
        } else if(op == "respoint") {
            int i, v; ss >> i >> v; res->setpoint(i, v);
        } else if(op == "ressmooth") {
            res->smooth();
        } else if(op == "resinterp") {
            int t; ss >> t; res->interpolatepeaks(t);
        } else if(op == "resrandomize") {
            int t; unsigned st; ss >> t >> st;
            sprng(st);
            res->randomize(t);
            wu(prng_state);
        } else if(op == "resparams") {
            wi(res->Penabled); wi(res->PmaxdB); wi(res->Pcenterfreq);
            wi(res->Poctavesfreq); wi(res->Pprotectthefundamental);
            for(int i = 0; i < N_RES_POINTS; ++i) wi(res->Prespoints[i]);
        } else if(op == "resresponse") {
            for(int i = 0; i < 64; ++i)
                wf(res->getfreqresponse(10.0f + 5.0f * i * i));
        } else if(op == "resfreqs") {
            wf(res->getcenterfreq()); wf(res->getoctavesfreq());
            wf(res->getfreqx(0.0f)); wf(res->getfreqx(0.5f));
            wf(res->getfreqpos(1000.0f));
        } else if(op == "resapply") {
            int n; float freq; ss >> n >> freq;
            std::vector<fft_t> d(N / 2, fft_t(1.0f, 0.5f));
            res->applyres(n, d.data(), freq);
            for(auto &c : d) { wf(c.real()); wf(c.imag()); }
        } else if(op == "ws") {
            int t, d, of, fp; ss >> t >> d >> of >> fp;
            float x[256];
            for(int i = 0; i < 256; ++i) x[i] = (i - 128) / 80.0f;
            waveShapeSmps(256, x, t, d, of, fp);
            for(float v : x) wf(v);
        } else {
            fprintf(stderr, "unknown op %s\n", op.c_str());
            return 1;
        }
    }
    return 0;
}
