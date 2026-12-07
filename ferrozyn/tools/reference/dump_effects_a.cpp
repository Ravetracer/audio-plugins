// dump_effects_a -- runs the original C++ Reverb, Echo, Chorus, Phaser and
// Alienwah over the cases in engine/tests/fixtures/effects_a/cases.txt and
// writes one fixture per case to <outdir>/<name>.bin.
//
//   dump_effects_a <cases.txt> <outdir>
//
// Case line: name fx=<reverb|echo|chorus|phaser|alienwah> preset=N ins=0|1
//            sr=N bs=N blocks=N seed=N [tol=dB] [at=block:par:value ...]
// An op with par -1 calls setpreset(value), par -2 cleanup(). Ops of one
// block run in the order given, before that block is processed. tol is read
// by the Rust test only.
//
// Fixture layout (little-endian):
//   u32 stride, u32 count            decimated samples: every stride-th
//   f32 l[count], f32 r[count]       output sample of the whole run
//   u32 blocks, f32 el[blocks], f32 er[blocks]
//                                    per block sum of squares (in double)
//   u8 getpar[16]                    getpar(0..15) after the run
//   f32 outvolume, f32 volume        the base fields after the run
//   u32 prng_state                   the generator after the run
//
// The input signal (an impulse, a decaying triangle plus noise, a second
// impulse and a noise burst) uses only + - * on floats and an integer LCG, so
// the Rust test produces it bit for bit.
#include "Misc/MiddleWare.h"
#include "Misc/Allocator.h"
#include "Misc/Util.h"
#include "Effects/Effect.h"
#include "Effects/Reverb.h"
#include "Effects/Echo.h"
#include "Effects/Chorus.h"
#include "Effects/Phaser.h"
#include "Effects/Alienwah.h"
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

struct Op { int block; int par; int value; };

struct Case {
    std::string name;
    std::map<std::string, std::string> kv;
    std::vector<Op> ops;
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
                c.ops.push_back({atoi(v.substr(0, c1).c_str()),
                                 atoi(v.substr(c1 + 1, c2 - c1 - 1).c_str()),
                                 atoi(v.substr(c2 + 1).c_str())});
            } else
                c.kv[k] = v;
        }
        cases.push_back(c);
    }
    return cases;
}

struct Signal {
    uint32_t lcg = 12345;
    uint32_t sr;
    explicit Signal(uint32_t sr_) : sr(sr_) {}
    float noise()
    {
        lcg = lcg * 1664525u + 1013904223u;
        return (float)(lcg >> 8) * (1.0f / 16777216.0f) * 2.0f - 1.0f;
    }
    static float tri(uint32_t n, uint32_t p)
    {
        float ph = (float)(n % p) / (float)p;
        return ph < 0.5f ? 4.0f * ph - 1.0f : 3.0f - 4.0f * ph;
    }
    void sample(uint32_t n, float &l, float &r)
    {
        const float nl = noise();
        const float nr = noise();
        const uint32_t n1 = sr / 4;
        const float e = n < n1 ? 1.0f - (float)n / (float)n1 : 0.0f;
        l = e * (0.5f * tri(n, 109) + 0.3f * nl);
        r = e * (0.5f * tri(n, 97) + 0.3f * nr);
        if(n == 0) {
            l += 1.0f;
            r += 0.7f;
        }
        if(n == sr / 2) {
            l += 0.5f;
            r -= 0.5f;
        }
        const uint32_t b0 = sr / 5 * 3, b1 = b0 + sr / 20;
        if(n >= b0 && n < b1) {
            l += 0.4f * nr;
            r += 0.4f * nl;
        }
    }
};

static void put32(FILE *f, uint32_t v) { fwrite(&v, 4, 1, f); }

int main(int argc, char **argv)
{
    if(argc < 3) {
        fprintf(stderr, "usage: dump_effects_a <cases.txt> <outdir>\n");
        return 1;
    }
    // Pin the mmap threshold so every pool below is a fresh, zeroed mapping.
    // Chorus reads dlNew2..drNew3 before it ever writes them (in the dual and
    // triple modes); from a fresh pool they are zero, as the port takes them.
    mallopt(M_MMAP_THRESHOLD, 1024 * 1024);
    auto cases = readCases(argv[1]);
    int idx = 0;
    for(const Case &c : cases) {
        const unsigned srate = c.geti("sr", 48000);
        const int bufsize = c.geti("bs", 256);
        const int blocks = c.geti("blocks", 100);
        const bool ins = c.geti("ins", 0) != 0;
        const int preset = c.geti("preset", 0);
        const std::string fx = c.kv.at("fx");

        AllocatorClass alloc;
        std::vector<float> efxoutl(bufsize), efxoutr(bufsize), smpl(bufsize), smpr(bufsize);
        EffectParams pars(alloc, ins, efxoutl.data(), efxoutr.data(), preset, srate,
                          bufsize, nullptr);
        sprng(c.geti("seed", 1));
        Effect *e = nullptr;
        if(fx == "reverb")
            e = alloc.alloc<Reverb>(pars);
        else if(fx == "echo")
            e = alloc.alloc<Echo>(pars);
        else if(fx == "chorus")
            e = alloc.alloc<Chorus>(pars);
        else if(fx == "phaser")
            e = alloc.alloc<Phaser>(pars);
        else if(fx == "alienwah")
            e = alloc.alloc<Alienwah>(pars);
        else {
            fprintf(stderr, "bad fx %s\n", fx.c_str());
            return 1;
        }

        const uint32_t total = (uint32_t)blocks * bufsize;
        uint32_t stride = (total + 127) / 128;
        stride |= 1;
        std::vector<float> decl, decr, el, er;
        Signal sig(srate);
        for(int b = 0; b < blocks; ++b) {
            for(const Op &op : c.ops)
                if(op.block == b) {
                    if(op.par == -1)
                        e->setpreset(op.value);
                    else if(op.par == -2)
                        e->cleanup();
                    else
                        e->changepar(op.par, op.value);
                }
            for(int i = 0; i < bufsize; ++i)
                sig.sample((uint32_t)(b * bufsize + i), smpl[i], smpr[i]);
            // as EffectMgr::out does
            for(int i = 0; i < bufsize; ++i) {
                efxoutl[i] = 0.0f;
                efxoutr[i] = 0.0f;
            }
            e->out(smpl.data(), smpr.data());
            double sl = 0.0, sr2 = 0.0;
            for(int i = 0; i < bufsize; ++i) {
                sl += (double)efxoutl[i] * (double)efxoutl[i];
                sr2 += (double)efxoutr[i] * (double)efxoutr[i];
                const uint32_t n = (uint32_t)(b * bufsize + i);
                if(n % stride == 0) {
                    decl.push_back(efxoutl[i]);
                    decr.push_back(efxoutr[i]);
                }
            }
            el.push_back((float)sl);
            er.push_back((float)sr2);
        }

        std::string path = std::string(argv[2]) + "/" + c.name + ".bin";
        FILE *f = fopen(path.c_str(), "wb");
        put32(f, stride);
        put32(f, (uint32_t)decl.size());
        fwrite(decl.data(), 4, decl.size(), f);
        fwrite(decr.data(), 4, decr.size(), f);
        put32(f, (uint32_t)blocks);
        fwrite(el.data(), 4, el.size(), f);
        fwrite(er.data(), 4, er.size(), f);
        for(int p = 0; p < 16; ++p) {
            unsigned char v = e->getpar(p);
            fwrite(&v, 1, 1, f);
        }
        fwrite(&e->outvolume, 4, 1, f);
        fwrite(&e->volume, 4, 1, f);
        put32(f, prng_state);
        fclose(f);
        alloc.dealloc(e);
        ++idx;
    }
    printf("%d cases\n", idx);
    return 0;
}
