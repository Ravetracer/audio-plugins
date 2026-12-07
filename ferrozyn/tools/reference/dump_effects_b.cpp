// dump_effects_b -- runs the original C++ effects Distortion, EQ,
// DynamicFilter, Sympathetic and Reverse over the cases in
// engine/tests/fixtures/effects_b/cases.txt. For each case it writes the
// decimated output (interleaved L/R, little-endian f32) to
// <outdir>/<name>.f32, and one line per case to <outdir>/pars.txt with the
// parameters (getpar 0..49), outvolume, volume and, for the EQ, the
// frequency response, floats as hex bits.
//
//   dump_effects_b <cases.txt> <outdir>
//
// Case line: name key=value ... with
//   fx=distortion|eq|dynfilter|sympathetic|reverse
//   sr= bs= ins=0|1 prot=0|1 blocks= dec= seed=
//   preset=N            setpreset(N) after construction (as EffectMgr does)
//   par=N:V             changepar(N, V) after the preset, in order
//   per= blen=          test signal burst period and length in samples
//   tempo= playing= sf= host=HB   clock, speedfactor, host buffer (samples)
//   at=B:op[:a[:b]]     before block B: par:N:V, preset:N, cleanup, noteon,
//                       play:V, sf:V, tempo:V, fpfreq:F, fpq:F
#include "Misc/MiddleWare.h"
#include "Misc/Allocator.h"
#include "Misc/Util.h"
#include "Misc/Time.h"
#include "Params/FilterParams.h"
#include "Effects/Effect.h"
#include "Effects/Distortion.h"
#include "Effects/EQ.h"
#include "Effects/DynamicFilter.h"
#include "Effects/Sympathetic.h"
#include "Effects/Reverse.h"
#include "Misc/WaveShapeSmps.h"
#include "DSP/AnalogFilter.h"
#include "globals.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cstdint>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>
#include <map>
#include <malloc.h>

zyn::MiddleWare *middleware = nullptr;

using namespace zyn;

struct Op { int block; std::string op; std::string a, b; };

struct Case {
    std::string name;
    std::map<std::string, std::string> kv;
    std::vector<std::pair<int, int>> pars;
    std::vector<Op> ops;
    float get(const char *k, float d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : strtof(it->second.c_str(), nullptr);
    }
    int geti(const char *k, int d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : atoi(it->second.c_str());
    }
    bool has(const char *k) const { return kv.count(k) != 0; }
};

static std::vector<std::string> split(const std::string &s, char c)
{
    std::vector<std::string> out;
    size_t p = 0;
    while(true) {
        size_t q = s.find(c, p);
        out.push_back(s.substr(p, q == std::string::npos ? std::string::npos : q - p));
        if(q == std::string::npos)
            break;
        p = q + 1;
    }
    return out;
}

static std::vector<Case> readCases(const char *path)
{
    std::vector<Case> cases;
    std::ifstream in(path);
    std::string line;
    while(std::getline(in, line)) {
        if(line.empty() || line[0] == '#')
            continue;
        std::istringstream ss(line);
        Case c;
        ss >> c.name;
        std::string tok;
        while(ss >> tok) {
            auto eq = tok.find('=');
            std::string k = tok.substr(0, eq), v = tok.substr(eq + 1);
            if(k == "at") {
                auto p = split(v, ':');
                Op o{atoi(p[0].c_str()), p[1], p.size() > 2 ? p[2] : "", p.size() > 3 ? p[3] : ""};
                c.ops.push_back(o);
            } else if(k == "par") {
                auto p = split(v, ':');
                c.pars.push_back({atoi(p[0].c_str()), atoi(p[1].c_str())});
            } else
                c.kv[k] = v;
        }
        cases.push_back(c);
    }
    return cases;
}

// The test signal: bursts of a triangle and noise under a squared decay,
// with an impulse at the start of each burst. Integer and plain float
// arithmetic only, so the Rust test computes the same values.
struct Signal {
    uint32_t noise = 12345;
    long n = 0;
    long per, blen;
    void next(float &l, float &r)
    {
        long m = n % per;
        noise = noise * 1664525u + 1013904223u;
        float nz = (float)(noise >> 9) * (1.0f / 4194304.0f) - 1.0f;
        l = r = 0.0f;
        if(m == 0) {
            l = 1.0f;
            r = 0.7f;
        }
        if(m < blen) {
            float e = 1.0f - (float)m / (float)blen;
            e = e * e;
            uint32_t pl = (uint32_t)(m * 997) & 0xffff, pr = (uint32_t)(m * 1301) & 0xffff;
            float tl = fabsf((float)pl * (1.0f / 32768.0f) - 1.0f) * 2.0f - 1.0f;
            float tr = fabsf((float)pr * (1.0f / 32768.0f) - 1.0f) * 2.0f - 1.0f;
            l += e * (0.5f * tl + 0.25f * nz);
            r += e * (0.5f * tr - 0.25f * nz);
        }
        n++;
    }
};

static uint32_t bits(float f)
{
    uint32_t u;
    memcpy(&u, &f, 4);
    return u;
}

int main(int argc, char **argv)
{
    if(argc < 3) {
        fprintf(stderr, "usage: %s <cases.txt> <outdir>\n", argv[0]);
        return 1;
    }
    // A fixed threshold: every allocator pool is a fresh (zeroed) mapping,
    // so uninitialised members read as 0 in every case.
    mallopt(M_MMAP_THRESHOLD, 1024 * 1024);

    auto cases = readCases(argv[1]);
    std::string outdir = argv[2];
    FILE *parsf = fopen((outdir + "/pars.txt").c_str(), "w");

    for(auto &c : cases) {
        const unsigned sr = c.geti("sr", 48000);
        const int bs = c.geti("bs", 256);
        const bool ins = c.geti("ins", 1);
        const bool prot = c.geti("prot", 0);
        const int blocks = c.geti("blocks", 100);
        const int dec = c.geti("dec", 16);
        const std::string fx = c.kv["fx"];

        AllocatorClass alloc;
        sprng(c.geti("seed", 1));

        AbsTime time((float)bs / (float)sr, bs);
        time.tempo = c.geti("tempo", 120);
        time.beatsPerBar = 4.0f;
        time.beatType = 4.0f;
        time.playing = c.geti("playing", 0);
        time.bar = 1;
        time.beat = 1;
        time.tick = 0.0f;
        const int host = c.geti("host", 0);
        long hostSamples = 0;

        FilterParams *fp = nullptr;
        if(fx == "dynfilter") {
            // EffectMgr: FilterParams(in_effect), relocated for effect 8
            fp = new FilterParams(in_effect, &time);
            fp->updateLoc(dynfilter_0);
        }

        std::vector<float> outl(bs), outr(bs), inl(bs), inr(bs);
        EffectParams pars(alloc, ins, outl.data(), outr.data(), 0, sr, bs, fp, prot, &time);
        Effect *e = nullptr;
        Reverse *rev = nullptr;
        if(fx == "distortion")
            e = alloc.alloc<Distortion>(pars);
        else if(fx == "eq")
            e = alloc.alloc<EQ>(pars);
        else if(fx == "dynfilter")
            e = alloc.alloc<DynamicFilter>(pars);
        else if(fx == "sympathetic")
            e = alloc.alloc<Sympathetic>(pars);
        else if(fx == "reverse")
            e = rev = alloc.alloc<Reverse>(pars, &time);
        else {
            fprintf(stderr, "unknown fx %s\n", fx.c_str());
            return 1;
        }
        if(c.has("sf"))
            e->speedfactor = c.get("sf", 0.0f);
        if(c.has("preset"))
            e->setpreset(c.geti("preset", 0));
        for(auto &p : c.pars)
            e->changepar(p.first, p.second);

        Signal sig;
        sig.per = c.geti("per", blocks * bs);
        sig.blen = c.geti("blen", 4096);

        std::vector<float> out;
        for(int b = 0; b < blocks; ++b) {
            for(auto &o : c.ops) {
                if(o.block != b)
                    continue;
                if(o.op == "par")
                    e->changepar(atoi(o.a.c_str()), atoi(o.b.c_str()));
                else if(o.op == "preset")
                    e->setpreset(atoi(o.a.c_str()));
                else if(o.op == "cleanup")
                    e->cleanup();
                else if(o.op == "noteon")
                    rev->update();
                else if(o.op == "play")
                    time.playing = atoi(o.a.c_str());
                else if(o.op == "sf")
                    e->speedfactor = strtof(o.a.c_str(), nullptr);
                else if(o.op == "tempo")
                    time.tempo = atoi(o.a.c_str());
                else if(o.op == "fpfreq") {
                    fp->basefreq = strtof(o.a.c_str(), nullptr);
                    fp->changed = true;
                } else if(o.op == "fpq") {
                    fp->baseq = strtof(o.a.c_str(), nullptr);
                    fp->changed = true;
                } else {
                    fprintf(stderr, "unknown op %s\n", o.op.c_str());
                    return 1;
                }
            }
            // a host clock: new position at the start of each host buffer
            if(host > 0 && time.playing) {
                if(hostSamples % host == 0) {
                    double ticks = (double)hostSamples * time.tempo / 60.0 * time.ppq / sr;
                    long beats = (long)floor(ticks / time.ppq);
                    time.tick = (float)(ticks - (double)beats * time.ppq);
                    time.beat = (int)(beats % 4) + 1;
                    time.bar = (int)(beats / 4) + 1;
                }
                hostSamples += bs;
            }
            for(int i = 0; i < bs; ++i)
                sig.next(inl[i], inr[i]);
            e->out(inl.data(), inr.data());
            for(int i = 0; i < bs; ++i) {
                long n = (long)b * bs + i;
                if(n % dec == 0) {
                    out.push_back(outl[i]);
                    out.push_back(outr[i]);
                }
            }
            time++;
        }

        FILE *f = fopen((outdir + "/" + c.name + ".f32").c_str(), "wb");
        fwrite(out.data(), sizeof(float), out.size(), f);
        fclose(f);

        fprintf(parsf, "%s", c.name.c_str());
        for(int n = 0; n < 50; ++n)
            fprintf(parsf, " %d", e->getpar(n));
        fprintf(parsf, " | %08x %08x", bits(e->outvolume), bits(e->volume));
        if(fx == "eq") {
            fprintf(parsf, " |");
            const float freqs[] = {20.0f, 100.0f, 440.0f, 1000.0f, 3000.0f, 10000.0f, 18000.0f};
            for(float fr : freqs)
                fprintf(parsf, " %08x", bits(e->getfreqresponse(fr)));
        }
        fprintf(parsf, "\n");

        alloc.dealloc(e);
        delete fp;
    }
    fclose(parsf);

    // waveShapeSmps on its own: every type over a ramp, for a few settings
    std::vector<float> ws;
    const unsigned char drives[] = {20, 90, 127};
    const unsigned char offpar[][2] = {{64, 32}, {30, 100}};
    for(int type = 1; type <= 17; ++type)
        for(auto drive : drives)
            for(auto &op : offpar) {
                float buf[64];
                for(int i = 0; i < 64; ++i)
                    buf[i] = ((float)i * (1.0f / 32.0f) - 1.0f) * 1.3f;
                waveShapeSmps(64, buf, type, drive, op[0], op[1]);
                ws.insert(ws.end(), buf, buf + 64);
            }
    FILE *wf = fopen((outdir + "/waveshape.f32").c_str(), "wb");
    fwrite(ws.data(), sizeof(float), ws.size(), wf);
    fclose(wf);

    // AnalogFilter::computeCoeff over a grid, to tell the shared filter's
    // coefficient error apart from the effects' own code.
    std::vector<float> co;
    const float rates[2] = {44100.0f, 48000.0f};
    const float freqs[4] = {30.0f, 98.3f, 1000.0f, 9000.0f};
    const float qs[3] = {0.3f, 1.0f, 7.5f};
    const float gains[2] = {1.0f, 20.5f};
    for(float fs : rates)
        for(int type = 0; type < 9; ++type)
            for(float f : freqs)
                for(float q : qs)
                    for(float g : gains)
                        for(int st = 0; st < 3; st += 2) {
                            int order = 0;
                            AnalogFilter::Coeff k =
                                AnalogFilter::computeCoeff(type, f, q, st, g, fs, order);
                            co.push_back(k.c[0]); co.push_back(k.c[1]); co.push_back(k.c[2]);
                            co.push_back(k.d[1]); co.push_back(k.d[2]);
                        }
    FILE *cf = fopen((outdir + "/coeffs.f32").c_str(), "wb");
    fwrite(co.data(), sizeof(float), co.size(), cf);
    fclose(cf);
    return 0;
}
