// dump_sub -- runs the original C++ SUBnote over the cases in
// engine/tests/fixtures/sub_note/cases.txt and writes, per case:
//
//   <outdir>/<name>.f32      the kept blocks (see keep()), each as L[bs] R[bs],
//                            little-endian f32
//   <outdir>/<name>.rms.f32  the RMS of L and R of every block rendered
//   <outdir>/summary.txt     "<name> <blocks rendered> <finished block or -1>"
//
// The note is driven the way Part drives it: events of a block, noteout,
// the portamento update, then the clock tick. See cases.txt for the format.
//
//   dump_sub <cases.txt> <bankdir> <outdir>
#include "Misc/MiddleWare.h"
#include "Misc/Allocator.h"
#include "Misc/Util.h"
#include "Misc/Time.h"
#include "Misc/XMLwrapper.h"
#include "Params/SUBnoteParameters.h"
#include "Params/EnvelopeParams.h"
#include "Params/FilterParams.h"
#include "Params/Controller.h"
#include "Synth/SUBnote.h"
#include "Synth/Portamento.h"
#include "globals.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <map>
#include <sstream>
#include <string>
#include <vector>

zyn::MiddleWare *middleware = nullptr;

using namespace zyn;

struct Op { int block; std::string op; float value; };

struct Case {
    std::string name;
    std::map<std::string, std::string> kv;
    std::vector<Op> ops;
    std::string get(const char *k, const char *d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : it->second;
    }
    float getf(const char *k, float d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : strtof(it->second.c_str(), nullptr);
    }
    int geti(const char *k, int d) const {
        auto it = kv.find(k);
        return it == kv.end() ? d : atoi(it->second.c_str());
    }
    bool has(const char *k) const { return kv.count(k) != 0; }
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
                auto c1 = v.find(':'), c2 = v.rfind(':');
                c.ops.push_back({atoi(v.substr(0, c1).c_str()), v.substr(c1 + 1, c2 - c1 - 1),
                                 strtof(v.substr(c2 + 1).c_str(), nullptr)});
            } else
                c.kv[k] = v;
        }
        cases.push_back(c);
    }
    return cases;
}

// "i:v,i:v,..."
static std::vector<std::pair<int, int>> pairs(const std::string &s)
{
    std::vector<std::pair<int, int>> out;
    std::stringstream ss(s);
    std::string item;
    while(std::getline(ss, item, ',')) {
        auto c = item.find(':');
        out.push_back({atoi(item.substr(0, c).c_str()), atoi(item.substr(c + 1).c_str())});
    }
    return out;
}

static void applyParams(const Case &c, SUBnoteParameters &p)
{
    if(c.has("stages")) p.Pnumstages = c.geti("stages", 2);
    if(c.has("bw")) p.Pbandwidth = c.geti("bw", 40);
    if(c.has("bwscale")) p.Pbwscale = c.geti("bwscale", 64);
    if(c.has("magtype")) p.Phmagtype = c.geti("magtype", 0);
    if(c.has("start")) p.Pstart = c.geti("start", 1);
    if(c.has("stereo")) p.Pstereo = c.geti("stereo", 1);
    if(c.has("pan")) p.PPanning = c.geti("pan", 64);
    if(c.has("vol")) p.Volume = c.getf("vol", 0);
    if(c.has("sense")) p.AmpVelocityScaleFunction = c.getf("sense", 70.86f);
    if(c.has("fixed")) p.Pfixedfreq = c.geti("fixed", 0);
    if(c.has("fixedet")) p.PfixedfreqET = c.geti("fixedet", 0);
    if(c.has("bend")) p.PBendAdjust = c.geti("bend", 88);
    if(c.has("offset")) p.POffsetHz = c.geti("offset", 64);
    if(c.has("detune")) p.PDetune = c.geti("detune", 8192);
    if(c.has("cdetune")) p.PCoarseDetune = c.geti("cdetune", 0);
    if(c.has("dtype")) p.PDetuneType = c.geti("dtype", 1);
    if(c.has("freqenv")) p.PFreqEnvelopeEnabled = c.geti("freqenv", 0);
    if(c.has("bwenv")) p.PBandWidthEnvelopeEnabled = c.geti("bwenv", 0);
    if(c.has("filter")) p.PGlobalFilterEnabled = c.geti("filter", 0);
    if(c.has("fvs")) p.PGlobalFilterVelocityScale = c.geti("fvs", 0);
    if(c.has("fvsf")) p.PGlobalFilterVelocityScaleFunction = c.geti("fvsf", 64);
    if(c.has("fcat")) p.GlobalFilter->Pcategory = c.geti("fcat", 0);
    if(c.has("ftype")) p.GlobalFilter->Ptype = c.geti("ftype", 2);
    if(c.has("fstages")) p.GlobalFilter->Pstages = c.geti("fstages", 0);
    if(c.has("ffreq")) p.GlobalFilter->basefreq = c.getf("ffreq", 1000);
    if(c.has("fq")) p.GlobalFilter->baseq = c.getf("fq", 1);
    if(c.has("ftrack")) p.GlobalFilter->freqtracking = c.getf("ftrack", 0);
    if(c.has("spread")) {
        int t, a, b, d;
        sscanf(c.get("spread", "0:0:0:0").c_str(), "%d:%d:%d:%d", &t, &a, &b, &d);
        p.POvertoneSpread.type = t;
        p.POvertoneSpread.par1 = a;
        p.POvertoneSpread.par2 = b;
        p.POvertoneSpread.par3 = d;
        p.updateFrequencyMultipliers();
    }
    if(c.has("hmag"))
        for(auto &pr : pairs(c.get("hmag", "")))
            p.Phmag[pr.first] = pr.second;
    if(c.has("relbw"))
        for(auto &pr : pairs(c.get("relbw", "")))
            p.Phrelbw[pr.first] = pr.second;
}

static bool keep(const Case &c, int b)
{
    const int stride = c.geti("stride", 16);
    const int rel = c.geti("rel", -10);
    if(b < 3 || b % stride == 0 || b == rel || b == rel + 1)
        return true;
    for(auto &o : c.ops)
        if(b == o.block || b == o.block + 1)
            return true;
    return false;
}

int main(int argc, char **argv)
{
    if(argc < 4) {
        fprintf(stderr, "usage: dump_sub <cases.txt> <bankdir> <outdir>\n");
        return 1;
    }
    auto cases = readCases(argv[1]);
    const std::string bank = argv[2], outdir = argv[3];
    FILE *summary = fopen((outdir + "/summary.txt").c_str(), "w");

    for(const Case &c : cases) {
        SYNTH_T synth;
        synth.samplerate = c.geti("sr", 48000);
        synth.buffersize = c.geti("bs", 256);
        synth.alias(false);
        AbsTime time(synth);
        Controller ctl(synth, &time);
        AllocatorClass memory;

        SUBnoteParameters pars(&time);
        if(c.has("xiz")) {
            XMLwrapper xml;
            std::string path = bank + "/" + c.get("xiz", "");
            for(char &ch : path)
                if(ch == '|')
                    ch = ' ';
            if(xml.loadXMLfile(path) < 0 || !xml.enterbranch("INSTRUMENT")
               || !xml.enterbranch("INSTRUMENT_KIT") || !xml.enterbranch("INSTRUMENT_KIT_ITEM", 0)
               || !xml.enterbranch("SUB_SYNTH_PARAMETERS")) {
                fprintf(stderr, "%s: cannot load %s\n", c.name.c_str(), path.c_str());
                return 1;
            }
            pars.getfromXML(xml);
        }
        applyParams(c, pars);

        Portamento *port = nullptr;
        Portamento portObj(ctl, synth, false, 0, 0, 0);
        const float note = c.getf("note", 8.7813597f);
        if(c.has("port")) {
            ctl.portamento.portamento = 1;
            ctl.portamento.time = c.geti("ptime", 64);
            portObj.init(ctl, synth, true, c.getf("port", 8.0f), c.getf("port", 8.0f), note);
            if(portObj.active)
                port = &portObj;
        }

        const float vel = c.getf("vel", 0.8f);
        const unsigned seed = (unsigned)c.geti("seed", 1);
        sprng(seed);
        SynthParams sp{memory, ctl, synth, time, vel, port, note, false, seed};
        SUBnote *n = new SUBnote(&pars, sp, nullptr, nullptr, c.geti("cpm", 1) != 0);

        const int maxblocks = c.geti("blocks", 100);
        const int rel = c.geti("rel", -10);
        std::vector<float> l(synth.buffersize), r(synth.buffersize);
        FILE *fo = fopen((outdir + "/" + c.name + ".f32").c_str(), "wb");
        FILE *fr = fopen((outdir + "/" + c.name + ".rms.f32").c_str(), "wb");
        int finished = -1, b;
        for(b = 0; b < maxblocks; ++b) {
            for(auto &o : c.ops) {
                if(o.block != b)
                    continue;
                if(o.op == "pitch")
                    ctl.setpitchwheel((int)o.value);
                else if(o.op == "bwctl")
                    ctl.setbandwidth((int)o.value);
                else if(o.op == "fc")
                    ctl.setfiltercutoff((int)o.value);
                else if(o.op == "legato") {
                    LegatoParams lp{vel, port, o.value, false, seed};
                    n->legatonote(lp);
                } else if(o.op.rfind("hmag", 0) == 0) {
                    pars.Phmag[atoi(o.op.c_str() + 4)] = (unsigned char)o.value;
                    pars.last_update_timestamp = time.time();
                } else if(o.op == "bwpar") {
                    pars.Pbandwidth = (unsigned char)o.value;
                    pars.last_update_timestamp = time.time();
                } else {
                    fprintf(stderr, "%s: unknown op %s\n", c.name.c_str(), o.op.c_str());
                    return 1;
                }
            }
            if(b == rel)
                n->releasekey();
            n->noteout(l.data(), r.data());
            double sl = 0, sr = 0;
            for(int i = 0; i < synth.buffersize; ++i) {
                sl += (double)l[i] * l[i];
                sr += (double)r[i] * r[i];
            }
            float rms[2] = {(float)sqrt(sl / synth.buffersize), (float)sqrt(sr / synth.buffersize)};
            fwrite(rms, 4, 2, fr);
            if(keep(c, b)) {
                fwrite(l.data(), 4, synth.buffersize, fo);
                fwrite(r.data(), 4, synth.buffersize, fo);
            }
            if(n->finished()) {
                finished = b;
                ++b;
                break;
            }
            if(port)
                port->update();
            time++;
        }
        fclose(fo);
        fclose(fr);
        fprintf(summary, "%s %d %d\n", c.name.c_str(), b, finished);
        delete n;
    }
    fclose(summary);
    return 0;
}
