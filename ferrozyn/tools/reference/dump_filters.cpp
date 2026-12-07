// dump_filters -- runs the original C++ filters over the cases in
// engine/tests/fixtures/filters/cases.txt and writes each case's output as
// little-endian f32 to <outdir>/<name>.f32. Also writes coefficient tables
// (coeffs.txt). See cases.txt for the format.
//
//   dump_filters <cases.txt> <outdir>
#include "Misc/MiddleWare.h"
#include "Misc/Allocator.h"
#include "Misc/Util.h"
#include "Params/FilterParams.h"
#include "DSP/Filter.h"
#include "DSP/AnalogFilter.h"
#include "DSP/SVFilter.h"
#include "DSP/MoogFilter.h"
#include "DSP/CombFilter.h"
#include "DSP/FormantFilter.h"
#include "globals.h"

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

struct Op { int block; std::string op; float value; };
struct Jump { int block; float freq; };

struct Case {
    std::string name;
    std::map<std::string, std::string> kv;
    std::vector<Op> ops;
    std::vector<Jump> jumps;
    float get(const char *k, float d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : strtof(it->second.c_str(), nullptr);
    }
    int geti(const char *k, int d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : atoi(it->second.c_str());
    }
};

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
                auto c1 = v.find(':'), c2 = v.find(':', c1 + 1);
                c.ops.push_back({atoi(v.substr(0, c1).c_str()), v.substr(c1 + 1, c2 - c1 - 1),
                                 strtof(v.substr(c2 + 1).c_str(), nullptr)});
            } else if(k == "jump") {
                auto c1 = v.find(':');
                c.jumps.push_back({atoi(v.substr(0, c1).c_str()), strtof(v.substr(c1 + 1).c_str(), nullptr)});
            } else
                c.kv[k] = v;
        }
        cases.push_back(c);
    }
    return cases;
}

static void applyOp(Filter *f, const Op &op)
{
    const std::string &o = op.op;
    if(o == "setq") { f->setq(op.value); return; }
    if(o == "setgain") { f->setgain(op.value); return; }
    if(auto *a = dynamic_cast<AnalogFilter*>(f)) {
        if(o == "settype") a->settype((int)op.value);
        else if(o == "setstages") a->setstages((int)op.value);
        else { fprintf(stderr, "bad op %s\n", o.c_str()); exit(1); }
    } else if(auto *s = dynamic_cast<SVFilter*>(f)) {
        if(o == "settype") s->settype((int)op.value);
        else if(o == "setstages") s->setstages((int)op.value);
        else { fprintf(stderr, "bad op %s\n", o.c_str()); exit(1); }
    } else if(auto *m = dynamic_cast<MoogFilter*>(f)) {
        if(o == "settype") m->settype((unsigned char)op.value);
        else { fprintf(stderr, "bad op %s\n", o.c_str()); exit(1); }
    } else if(auto *c = dynamic_cast<CombFilter*>(f)) {
        if(o == "settype") c->settype((unsigned char)op.value);
        else if(o == "sethpf") c->sethpf((unsigned char)op.value);
        else if(o == "setlpf") c->setlpf((unsigned char)op.value);
        else { fprintf(stderr, "bad op %s\n", o.c_str()); exit(1); }
    } else {
        fprintf(stderr, "bad op %s\n", o.c_str());
        exit(1);
    }
}

static uint32_t bits(float f) { uint32_t u; memcpy(&u, &f, 4); return u; }

static void dumpCoeffs(const char *outdir)
{
    std::string path = std::string(outdir) + "/coeffs.txt";
    FILE *f = fopen(path.c_str(), "w");
    const float freqs[] = {20.0f, 1000.0f, 5555.5f, 30000.0f};
    const float qs[] = {0.1f, 1.0f, 50.0f};
    const float gains[] = {0.25f, 3.98f};
    for(int type = 0; type <= 8; ++type)
        for(int stages = 0; stages <= 2; stages += 2)
            for(float fr : freqs)
                for(float q : qs)
                    for(float g : gains) {
                        int order = -1;
                        auto c = AnalogFilter::computeCoeff(type, fr, q, stages, g, 44100.0f, order);
                        fprintf(f, "an %d %d %08x %08x %08x %d %08x %08x %08x %08x %08x\n",
                                type, stages, bits(fr), bits(q), bits(g), order,
                                bits(c.c[0]), bits(c.c[1]), bits(c.c[2]), bits(c.d[1]), bits(c.d[2]));
                    }
    for(int type = 0; type <= 3; ++type)
        for(int stages = 0; stages <= 2; stages += 2)
            for(float fr : freqs)
                for(float q : qs)
                    for(float g : gains) {
                        auto r = SVFilter::computeResponse(type, fr, q, stages, g, 48000.0f);
                        fprintf(f, "sv %d %d %08x %08x %08x %08x %08x %08x %08x %08x %08x\n",
                                type, stages, bits(fr), bits(q), bits(g),
                                bits(r.b[0]), bits(r.b[1]), bits(r.b[2]),
                                bits(r.a[0]), bits(r.a[1]), bits(r.a[2]));
                    }
    // H() of a few filters
    for(int type = 0; type <= 8; ++type)
        for(int stages = 0; stages <= 2; ++stages) {
            AnalogFilter a(type, 1000.0f, 3.0f, stages, 44100, 128);
            a.setgain(6.0f);
            for(float fr : freqs)
                fprintf(f, "H %d %d %08x %08x\n", type, stages, bits(fr), bits(a.H(fr)));
        }
    fclose(f);
}

int main(int argc, char **argv)
{
    if(argc < 3) {
        fprintf(stderr, "usage: dump_filters <cases.txt> <outdir>\n");
        return 1;
    }
    // Pin the mmap threshold so every pool below is a fresh, zeroed mapping
    // (glibc otherwise raises the threshold after the first free and serves
    // the next pool from reused heap memory).
    mallopt(M_MMAP_THRESHOLD, 1024 * 1024);
    auto cases = readCases(argv[1]);
    int idx = 0;
    for(const Case &c : cases) {
        const unsigned srate = c.geti("srate", 44100);
        const int bufsize = c.geti("bufsize", 128);
        const int blocks = c.geti("blocks", 8);

        // A fresh pool per case: CombFilter::lpfDelay and
        // AnalogFilter::beforeFirstTick are read before they are initialised,
        // so their values come from the pool memory, which is zero when new.
        // The port takes them as zero.
        AllocatorClass alloc;
        sprng(0x1234 + idx);
        FilterParams pars(in_effect);
        pars.Pcategory = c.geti("cat", 0);
        pars.Ptype = c.geti("type", 0);
        pars.Pstages = c.geti("stages", 0);
        pars.baseq = c.get("q", pars.baseq);
        pars.gain = c.get("gain", 0.0f);
        pars.Pnumformants = c.geti("nform", pars.Pnumformants);
        pars.Pformantslowness = c.geti("slow", pars.Pformantslowness);
        pars.Pvowelclearness = c.geti("clear", pars.Pvowelclearness);
        pars.Psequencesize = c.geti("seqsize", pars.Psequencesize);
        pars.Psequencestretch = c.geti("stretch", pars.Psequencestretch);
        pars.Psequencereversed = c.geti("rev", 0) != 0;
        pars.Pcenterfreq = c.geti("center", pars.Pcenterfreq);
        pars.Poctavesfreq = c.geti("octaves", pars.Poctavesfreq);
        pars.Plpf = c.geti("lpf", pars.Plpf);
        pars.Phpf = c.geti("hpf", pars.Phpf);
        if(c.geti("vpat", 0))
            for(int j = 0; j < FF_MAX_VOWELS; ++j)
                for(int i = 0; i < FF_MAX_FORMANTS; ++i) {
                    pars.Pvowels[j].formants[i].amp = (37 * j + 11 * i) % 128;
                    pars.Pvowels[j].formants[i].q   = (23 * j + 7 * i + 20) % 128;
                }

        Filter *filter = Filter::generate(alloc, &pars, srate, bufsize);

        uint32_t x = 0x9E3779B9u ^ (uint32_t)idx;
        float freq = c.get("f0", 1000.0f), fmul = c.get("fmul", 1.0f);
        float q = c.get("q0", 1.0f), qmul = c.get("qmul", 1.0f);
        const bool onlyFreq = c.kv.count("mode") && c.kv.at("mode") == "f";

        std::vector<float> out;
        std::vector<float> buf(bufsize);
        for(int b = 0; b < blocks; ++b) {
            for(const Jump &j : c.jumps)
                if(j.block == b)
                    freq = j.freq;
            for(const Op &op : c.ops)
                if(op.block == b)
                    applyOp(filter, op);
            if(onlyFreq)
                filter->setfreq(freq);
            else
                filter->setfreq_and_q(freq, q);
            freq *= fmul;
            q *= qmul;
            for(int i = 0; i < bufsize; ++i) {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                buf[i] = ((float)(x >> 8) / 8388608.0f - 1.0f) * 0.5f;
            }
            filter->filterout(buf.data());
            out.insert(out.end(), buf.begin(), buf.end());
        }
        alloc.dealloc(filter);

        std::string path = std::string(argv[2]) + "/" + c.name + ".f32";
        FILE *f = fopen(path.c_str(), "wb");
        fwrite(out.data(), sizeof(float), out.size(), f);
        fclose(f);
        ++idx;
    }
    dumpCoeffs(argv[2]);
    printf("%d cases\n", idx);
    return 0;
}
