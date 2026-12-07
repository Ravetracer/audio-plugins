// dump_envlfo -- reference fixtures for the envelope/LFO/controller/tuning/
// portamento port, from the original C++ classes.
//
//   dump_envlfo <fixture-dir>
//
// Every case is described by a spec line of key=value tokens that the Rust
// tests parse the same way, so the setups exist in one place only: here.
// Floats are written as the hex image of their bits.
#include "Misc/MiddleWare.h"
#include "Misc/Time.h"
#include "Misc/Util.h"
#include "Misc/XMLwrapper.h"
#include "Misc/Microtonal.h"
#include "Params/EnvelopeParams.h"
#include "Params/LFOParams.h"
#include "Params/Controller.h"
#include "Synth/Envelope.h"
#include "Synth/LFO.h"
#include "Synth/Portamento.h"
#include "globals.h"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cmath>
#include <string>
#include <vector>
#include <sstream>

using namespace zyn;

zyn::MiddleWare *middleware = nullptr;

namespace {

std::string dir;
const int gzip_zero = 0;

struct Tok { std::string k, v; };

std::vector<Tok> parse(const std::string &spec)
{
    std::vector<Tok> out;
    std::istringstream is(spec);
    std::string t;
    while(is >> t) {
        auto e = t.find('=');
        if(e == std::string::npos)
            out.push_back({t, ""});
        else
            out.push_back({t.substr(0, e), t.substr(e + 1)});
    }
    return out;
}

std::vector<std::string> split(const std::string &s, char c)
{
    std::vector<std::string> out;
    std::string cur;
    for(char ch : s) {
        if(ch == c) { out.push_back(cur); cur.clear(); }
        else cur += ch;
    }
    out.push_back(cur);
    return out;
}

std::string get(const std::vector<Tok> &t, const char *k, const char *def)
{
    for(auto &x : t)
        if(x.k == k)
            return x.v;
    return def;
}

unsigned hexf(float f) { unsigned u; memcpy(&u, &f, 4); return u; }

void putf(FILE *f, float v) { fprintf(f, " %08x", hexf(v)); }

FILE *open(const char *name)
{
    std::string p = dir + "/" + name;
    FILE *f = fopen(p.c_str(), "w");
    if(!f) { perror(p.c_str()); exit(1); }
    return f;
}

// ---------------------------------------------------------------- envelope

void applyEnv(EnvelopeParams &p, const std::vector<Tok> &toks)
{
    for(auto &t : toks) {
        const char *v = t.v.c_str();
        if(t.k == "loc") p.init(atoi(v));
        else if(t.k == "free") p.Pfreemode = atoi(v);
        else if(t.k == "pts") p.Penvpoints = atoi(v);
        else if(t.k == "sus") p.Penvsustain = atoi(v);
        else if(t.k == "str") p.Penvstretch = atoi(v);
        else if(t.k == "frc") p.Pforcedrelease = atoi(v);
        else if(t.k == "lin") p.Plinearenvelope = atoi(v);
        else if(t.k == "rep") p.Prepeating = atoi(v);
        else if(t.k == "adt") p.A_dt = strtof(v, 0);
        else if(t.k == "ddt") p.D_dt = strtof(v, 0);
        else if(t.k == "rdt") p.R_dt = strtof(v, 0);
        else if(t.k == "aval") p.PA_val = atoi(v);
        else if(t.k == "dval") p.PD_val = atoi(v);
        else if(t.k == "sval") p.PS_val = atoi(v);
        else if(t.k == "rval") p.PR_val = atoi(v);
        else if(t.k == "conv") p.converttofree();
        else if(t.k == "vals") {
            auto s = split(t.v, ',');
            for(size_t i = 0; i < s.size(); ++i) p.Penvval[i] = atoi(s[i].c_str());
        } else if(t.k == "dts") {
            auto s = split(t.v, ',');
            for(size_t i = 0; i < s.size(); ++i) p.envdt[i] = strtof(s[i].c_str(), 0);
        }
    }
}

EnvelopeParams *makeEnv(const std::vector<Tok> &toks)
{
    auto c = split(get(toks, "ctor", "64,0"), ',');
    auto *p = new EnvelopeParams(atoi(c[0].c_str()), atoi(c[1].c_str()), nullptr);
    applyEnv(*p, toks);
    return p;
}

void dumpEnvFields(FILE *f, const EnvelopeParams &p)
{
    fprintf(f, "fields %d %d %d %d %d %d %d", p.Pfreemode, p.Penvpoints, p.Penvsustain,
            p.Penvstretch, p.Pforcedrelease, p.Plinearenvelope, p.Prepeating);
    putf(f, p.A_dt); putf(f, p.D_dt); putf(f, p.R_dt);
    fprintf(f, " %d %d %d %d %d", p.PA_val, p.PD_val, p.PS_val, p.PR_val, (int)p.Envmode);
    for(int i = 0; i < MAX_ENVELOPE_POINTS; ++i) putf(f, p.envdt[i]);
    for(int i = 0; i < MAX_ENVELOPE_POINTS; ++i) fprintf(f, " %d", p.Penvval[i]);
    fprintf(f, "\n");
}

const char *envSpecs[] = {
    "ctor=64,1 loc=0 base=440 bs=256 sr=44100 fn=db n=200 rel=120",
    "ctor=64,1 loc=0 lin=1 base=440 bs=256 sr=44100 fn=db n=200 rel=120",
    "ctor=64,1 loc=0 base=220 bs=256 sr=44100 fn=env n=200 rel=80",
    "ctor=0,0 loc=1 base=440 bs=256 sr=44100 fn=env n=200 rel=60",
    "ctor=0,1 loc=2 str=127 base=1000 bs=256 sr=44100 fn=env n=300 rel=100",
    "ctor=0,0 loc=4 base=330 bs=256 sr=44100 fn=env n=200 rel=30",
    "ctor=64,0 loc=10 base=440 bs=256 sr=44100 fn=env n=200 rel=50",
    "ctor=64,1 loc=6 base=440 bs=256 sr=44100 fn=db n=300 rel=200",
    "ctor=64,1 loc=6 lin=1 base=440 bs=256 sr=44100 fn=db n=300 rel=200",
    "ctor=64,1 loc=0 free=1 pts=6 sus=3 vals=0,127,90,30,100,0 dts=0,0.05,0.1,0.08,0.06,0.2 rep=1 base=440 bs=256 sr=44100 fn=db n=300 rel=250",
    "ctor=0,1 loc=2 free=1 pts=5 sus=0 vals=64,127,0,100,64 dts=0,0.2,0.3,0.1,0.4 base=440 bs=256 sr=44100 fn=env n=250 rel=20",
    "ctor=64,1 loc=0 base=440 bs=256 sr=44100 fn=db n=100 fin=40",
    "ctor=64,1 loc=0 sval=0 conv base=440 bs=256 sr=44100 fn=db n=150",
    "ctor=64,1 loc=0 adt=0.5 conv base=440 bs=256 sr=44100 fn=db n=300 rel=10",
    "ctor=0,0 loc=7 base=100 bs=256 sr=44100 fn=env n=300 rel=5",
    "ctor=127,1 loc=9 base=55 bs=64 sr=96000 fn=env n=300 rel=200",
    "ctor=64,1 loc=0 free=1 pts=4 sus=10 base=440 bs=256 sr=44100 fn=db n=200 rel=30",
    "ctor=0,0 loc=5 free=1 rep=1 base=440 bs=256 sr=44100 fn=env n=300 rel=150",
    "ctor=64,1 loc=3 adt=0.03 conv base=880 bs=128 sr=48000 fn=db n=300 rel=100",
};

void dumpEnvelopes()
{
    FILE *f = open("envelope.txt");
    for(const char *spec : envSpecs) {
        auto toks = parse(spec);
        EnvelopeParams *p = makeEnv(toks);
        const int bs = atoi(get(toks, "bs", "256").c_str());
        const int sr = atoi(get(toks, "sr", "44100").c_str());
        const float bdt = (float)bs / (float)sr;
        Envelope env(*p, strtof(get(toks, "base", "440").c_str(), 0), bdt);
        const bool db = get(toks, "fn", "env") == "db";
        const int n = atoi(get(toks, "n", "100").c_str());
        const int rel = atoi(get(toks, "rel", "-1").c_str());
        const int fin = atoi(get(toks, "fin", "-1").c_str());
        fprintf(f, "case %s\nout", spec);
        for(int i = 0; i < n; ++i) {
            if(i == rel) env.releasekey();
            if(i == fin) env.forceFinish();
            putf(f, db ? env.envout_dB() : env.envout(false));
        }
        fprintf(f, "\nfinished %d\n", env.finished());
        delete p;
    }
    fclose(f);
}

// --------------------------------------------------------------------- LFO

void setLfo(LFOParams &p, const std::string &k, const std::string &val)
{
    const char *v = val.c_str();
    if(k == "freq") p.freq = strtof(v, 0);
    else if(k == "int") p.Pintensity = atoi(v);
    else if(k == "sp") p.Pstartphase = atoi(v);
    else if(k == "cut") p.Pcutoff = atoi(v);
    else if(k == "type") p.PLFOtype = atoi(v);
    else if(k == "rnd") p.Prandomness = atoi(v);
    else if(k == "frnd") p.Pfreqrand = atoi(v);
    else if(k == "delay") p.delay = strtof(v, 0);
    else if(k == "fin") p.fadein = strtof(v, 0);
    else if(k == "fout") p.fadeout = strtof(v, 0);
    else if(k == "cont") p.Pcontinous = atoi(v);
    else if(k == "num") p.numerator = atoi(v);
    else if(k == "den") p.denominator = atoi(v);
    else if(k == "str") p.Pstretch = atoi(v);
}

LFOParams *makeLfo(const std::vector<Tok> &toks, const AbsTime *time)
{
    std::string c = get(toks, "ctor", "default");
    LFOParams *p;
    if(c.rfind("loc:", 0) == 0)
        p = new LFOParams(atoi(c.c_str() + 4), time);
    else if(c.rfind("full:", 0) == 0) {
        auto a = split(c.substr(5), ',');
        p = new LFOParams(strtof(a[0].c_str(), 0), atoi(a[1].c_str()), atoi(a[2].c_str()),
                          atoi(a[3].c_str()), atoi(a[4].c_str()), atoi(a[5].c_str()),
                          strtof(a[6].c_str(), 0), strtof(a[7].c_str(), 0),
                          strtof(a[8].c_str(), 0), atoi(a[9].c_str()), atoi(a[10].c_str()), time);
    } else
        p = new LFOParams(time);
    for(auto &t : toks)
        setLfo(*p, t.k, t.v);
    return p;
}

const char *lfoSpecs[] = {
    "ctor=loc:0 int=64 base=440 seed=1 fn=amp n=200",
    "ctor=loc:1 int=100 type=1 sp=0 seed=2 base=440 n=200",
    "ctor=loc:2 int=80 type=2 cut=127 seed=3 n=200",
    "ctor=loc:2 int=80 type=2 cut=60 seed=3 n=200",
    "ctor=loc:0 int=127 type=3 rnd=50 seed=4 n=200",
    "ctor=loc:0 int=127 type=4 rnd=127 seed=5 n=200",
    "ctor=loc:3 type=5 frnd=40 seed=6 n=250",
    "ctor=loc:4 type=6 frnd=127 freq=7.5 seed=7 n=200",
    "ctor=loc:5 type=7 cut=100 freq=10 seed=8 n=200",
    "ctor=loc:5 type=7 cut=127 freq=10 seed=9 n=200",
    "ctor=loc:0 int=90 delay=0.3 fin=0.5 fout=0.4 seed=10 n=300 rel=150",
    "ctor=loc:0 int=90 delay=0.1 fin=2 fout=0.3 seed=11 n=300 rel=60",
    "ctor=loc:1 int=60 num=1 den=4 seed=12 n=300 tempochg=100:90",
    "ctor=loc:1 int=60 num=3 den=8 tempo=140 seed=13 n=200",
    "ctor=loc:0 int=70 cont=1 t0=1000 seed=14 n=200",
    "ctor=loc:0 int=40 seed=15 n=200 chg=50:int:120 chg=100:freq:12.5 chg=120:type:3 fn=amp",
    "ctor=loc:2 int=40 seed=15 n=200 chg=50:int:120 chg=100:freq:12.5 chg=120:type:7 chg=150:cut:30",
    "ctor=loc:4 str=0 base=880 seed=16 n=200",
    "ctor=loc:4 str=127 base=880 freq=80 seed=17 n=200",
    "ctor=default int=50 type=0 seed=18 n=100",
    "ctor=full:2.0,30,20,80,7,10,0.1,0.2,1.0,0,2 seed=19 n=200 rel=100",
    "ctor=loc:0 int=64 seed=20 rel=50 n=100",
    "ctor=loc:0 int=64 cut=20 type=2 bs=32 sr=8000 seed=21 n=300",
    "ctor=loc:1 int=64 frnd=90 rnd=90 type=1 cont=1 t0=77 seed=22 n=300 tempochg=10:200 chg=20:num:2 chg=20:den:3",
};

void dumpLfos()
{
    FILE *f = open("lfo.txt");
    for(const char *spec : lfoSpecs) {
        auto toks = parse(spec);
        const int bs = atoi(get(toks, "bs", "256").c_str());
        const int sr = atoi(get(toks, "sr", "44100").c_str());
        AbsTime time((float)bs / (float)sr, bs);
        time.tempo = atoi(get(toks, "tempo", "120").c_str());
        const int t0 = atoi(get(toks, "t0", "0").c_str());
        for(int i = 0; i < t0; ++i) time++;
        LFOParams *p = makeLfo(toks, &time);
        sprng(atoi(get(toks, "seed", "1").c_str()));
        LFO lfo(*p, strtof(get(toks, "base", "440").c_str(), 0), time);
        const bool amp = get(toks, "fn", "lfo") == "amp";
        const int n = atoi(get(toks, "n", "100").c_str());
        const int rel = atoi(get(toks, "rel", "-1").c_str());
        fprintf(f, "case %s\nout", spec);
        for(int i = 0; i < n; ++i) {
            for(auto &t : toks) {
                if(t.k == "tempochg") {
                    auto a = split(t.v, ':');
                    if(atoi(a[0].c_str()) == i) time.tempo = atoi(a[1].c_str());
                } else if(t.k == "chg") {
                    auto a = split(t.v, ':');
                    if(atoi(a[0].c_str()) == i) {
                        setLfo(*p, a[1], a[2]);
                        p->last_update_timestamp = time.time();
                    }
                }
            }
            if(i == rel) lfo.releasekey();
            putf(f, amp ? lfo.amplfoout() : lfo.lfoout());
            time++;
        }
        fprintf(f, "\nprng %u\n", (unsigned)prng_state);
        delete p;
    }
    fclose(f);
}

// -------------------------------------------------------------- controller

const char *ctlOps[] = {
    "pw 8191", "pw -8192", "split 1", "benddown -300", "pw -4096", "pw 4000",
    "bend 1200", "split 0", "exp 100", "expr_rcv 0", "exp 30", "expr_rcv 1",
    "pan 0", "pan 127", "pan_d 127", "pan_d 0", "fc 0", "fc 127", "fc_d 100",
    "fq 0", "fq 127", "fq_d 10", "bw 0", "bw 127", "bw_d 30", "bw 10", "bw_d 127",
    "bw_exp 1", "bw 100", "bw 0", "mw 0", "mw 127", "mw_d 20", "mw 10", "mw_d 127",
    "mw 30", "mw_exp 1", "mw 90", "fm 30", "fm_rcv 0", "fm 50", "vol 50",
    "vol_rcv 0", "vol_rcv 1", "sus 64", "sus 63", "sus_rcv 0", "sus 100",
    "port 64", "port 10", "port_rcv 0", "port 100", "rc 0", "rc 127", "rc_d 10",
    "rbw 0", "rbw 127", "rbw_d 127", "pn 6 5", "pn 99 5", "pn 98 7", "pn 6 64",
    "pn 38 3", "pn 99 1", "pn 6 10", "pn 38 2", "nrpn_rcv 0", "nrpn_rcv 1",
    "reset", "defaults",
};

void dumpCtlState(FILE *f, Controller &c)
{
    int a = 0, b = 0, d = 0, e = 0;
    int r = c.getnrpn(&a, &b, &d, &e);
    putf(f, c.pitchwheel.relfreq); putf(f, c.expression.relvolume);
    putf(f, c.panning.pan); putf(f, c.filtercutoff.relfreq);
    putf(f, c.filterq.relq); putf(f, c.bandwidth.relbw);
    putf(f, c.modwheel.relmod); putf(f, c.fmamp.relamp);
    putf(f, c.volume.volume);
    fprintf(f, " %d %d %d %d %d %d %d", c.sustain.sustain, c.portamento.portamento, r, a, b, d, e);
    putf(f, c.resonancecenter.relcenter); putf(f, c.resonancebandwidth.relbw);
    fprintf(f, "\n");
}

void dumpController()
{
    FILE *f = open("controller.txt");
    SYNTH_T synth;
    Controller c(synth, nullptr);
    fprintf(f, "init");
    dumpCtlState(f, c);
    for(const char *op : ctlOps) {
        std::istringstream is(op);
        std::string k;
        int v = 0, w = 0;
        is >> k >> v >> w;
        if(k == "pw") c.setpitchwheel(v);
        else if(k == "split") { c.pitchwheel.is_split = v; c.setpitchwheel(); }
        else if(k == "bend") { c.pitchwheel.bendrange = v; c.setpitchwheel(); }
        else if(k == "benddown") { c.pitchwheel.bendrange_down = v; c.setpitchwheel(); }
        else if(k == "exp") c.setexpression(v);
        else if(k == "expr_rcv") { c.expression.receive = v; c.setexpression(); }
        else if(k == "pan") c.setpanning(v);
        else if(k == "pan_d") { c.panning.depth = v; c.setpanning(); }
        else if(k == "fc") c.setfiltercutoff(v);
        else if(k == "fc_d") { c.filtercutoff.depth = v; c.setfiltercutoff(); }
        else if(k == "fq") c.setfilterq(v);
        else if(k == "fq_d") { c.filterq.depth = v; c.setfilterq(); }
        else if(k == "bw") c.setbandwidth(v);
        else if(k == "bw_d") { c.bandwidth.depth = v; c.setbandwidth(); }
        else if(k == "bw_exp") { c.bandwidth.exponential = v; c.setbandwidth(); }
        else if(k == "mw") c.setmodwheel(v);
        else if(k == "mw_d") { c.modwheel.depth = v; c.setmodwheel(); }
        else if(k == "mw_exp") { c.modwheel.exponential = v; c.setmodwheel(); }
        else if(k == "fm") c.setfmamp(v);
        else if(k == "fm_rcv") { c.fmamp.receive = v; c.setfmamp(); }
        else if(k == "vol") c.setvolume(v);
        else if(k == "vol_rcv") { c.volume.receive = v; c.setvolume(); }
        else if(k == "sus") c.setsustain(v);
        else if(k == "sus_rcv") { c.sustain.receive = v; c.setsustain(); }
        else if(k == "port") c.setportamento(v);
        else if(k == "port_rcv") c.portamento.receive = v;
        else if(k == "rc") c.setresonancecenter(v);
        else if(k == "rc_d") { c.resonancecenter.depth = v; c.setresonancecenter(); }
        else if(k == "rbw") c.setresonancebw(v);
        else if(k == "rbw_d") { c.resonancebandwidth.depth = v; c.setresonancebw(); }
        else if(k == "pn") c.setparameternumber(v, w);
        else if(k == "nrpn_rcv") c.NRPN.receive = v;
        else if(k == "reset") c.resetall();
        else if(k == "defaults") c.defaults();
        fprintf(f, "op %s|", op);
        dumpCtlState(f, c);
    }
    fclose(f);
}

void applyCtl(Controller &c, const std::vector<Tok> &toks)
{
    for(auto &t : toks) {
        int v = atoi(t.v.c_str());
        if(t.k == "port") c.portamento.portamento = v;
        else if(t.k == "auto") c.portamento.automode = v;
        else if(t.k == "time") c.portamento.time = v;
        else if(t.k == "prop") c.portamento.proportional = v;
        else if(t.k == "rate") c.portamento.propRate = v;
        else if(t.k == "depth") c.portamento.propDepth = v;
        else if(t.k == "thresh") c.portamento.pitchthresh = v;
        else if(t.k == "ttype") c.portamento.pitchthreshtype = v;
        else if(t.k == "updown") c.portamento.updowntimestretch = v;
        else if(t.k == "rcv") c.portamento.receive = v;
        else if(t.k == "bend") c.pitchwheel.bendrange = v;
        else if(t.k == "benddown") c.pitchwheel.bendrange_down = v;
        else if(t.k == "split") c.pitchwheel.is_split = v;
        else if(t.k == "pan_d") c.panning.depth = v;
        else if(t.k == "fc_d") c.filtercutoff.depth = v;
        else if(t.k == "fq_d") c.filterq.depth = v;
        else if(t.k == "bw_d") c.bandwidth.depth = v;
        else if(t.k == "mw_d") c.modwheel.depth = v;
        else if(t.k == "mw_exp") c.modwheel.exponential = v;
        else if(t.k == "expr_rcv") c.expression.receive = v;
        else if(t.k == "fm_rcv") c.fmamp.receive = v;
        else if(t.k == "vol_rcv") c.volume.receive = v;
        else if(t.k == "sus_rcv") c.sustain.receive = v;
        else if(t.k == "rc_d") c.resonancecenter.depth = v;
        else if(t.k == "rbw_d") c.resonancebandwidth.depth = v;
    }
}

// -------------------------------------------------------------- portamento

const char *portSpecs[] = {
    "port=1 running=1 old=8 oldp=8 new=9 n=40",
    "port=1 running=0 old=8 oldp=8 new=9 n=10",
    "port=1 auto=0 running=0 old=8 oldp=8 new=9 n=40",
    "port=1 ttype=0 running=1 old=8 oldp=8 new=9 n=10",
    "port=1 ttype=0 running=1 old=8 oldp=8 new=8.2 n=40",
    "port=1 ttype=1 thresh=12 running=1 old=8 oldp=8 new=8.5 n=10",
    "port=1 prop=1 rate=30 depth=100 running=1 old=8 oldp=8.5 new=7 n=120",
    "port=1 prop=1 rate=127 depth=0 running=1 old=7.3 oldp=7.1 new=7.9 n=60",
    "port=1 updown=100 running=1 old=9 oldp=9 new=8 n=40",
    "port=1 updown=127 running=1 old=9 oldp=9 new=8 n=10",
    "port=1 updown=20 running=1 old=8 oldp=8 new=9 n=40",
    "port=1 updown=0 running=1 old=8 oldp=8 new=9 n=10",
    "port=1 updown=0 running=1 old=9 oldp=9 new=8 n=40",
    "port=1 time=127 running=1 old=8 oldp=8 new=9 n=350",
    "port=1 time=0 running=1 old=8 oldp=8 new=9 n=20",
    "port=0 running=1 old=8 oldp=8 new=9 n=10",
    "port=1 running=1 old=8 oldp=8.4 new=8 n=10",
    "port=1 running=1 old=8.25 oldp=8.1 new=8 sr=96000 bs=64 n=320",
};

void dumpPortamento()
{
    FILE *f = open("portamento.txt");
    for(const char *spec : portSpecs) {
        auto toks = parse(spec);
        SYNTH_T synth;
        synth.samplerate = atoi(get(toks, "sr", "44100").c_str());
        synth.buffersize = atoi(get(toks, "bs", "256").c_str());
        synth.alias();
        Controller c(synth, nullptr);
        applyCtl(c, toks);
        Portamento p(c, synth, atoi(get(toks, "running", "1").c_str()),
                     strtof(get(toks, "old", "0").c_str(), 0),
                     strtof(get(toks, "oldp", "0").c_str(), 0),
                     strtof(get(toks, "new", "0").c_str(), 0));
        fprintf(f, "case %s\nactive %d\nout", spec, p.active);
        const int n = atoi(get(toks, "n", "10").c_str());
        if(p.active) {
            putf(f, p.freqdelta_log2);
            for(int i = 0; i < n; ++i) {
                p.update();
                putf(f, p.freqdelta_log2);
                fprintf(f, " %d", p.active);
            }
        }
        fprintf(f, "\n");
    }
    fclose(f);
}

// -------------------------------------------------------------- microtonal

std::string unbar(const std::string &s)
{
    std::string o = s;
    for(char &c : o) {
        if(c == '|') c = '\n';
        else if(c == '_') c = ' ';
    }
    for(size_t i; (i = o.find("%80")) != std::string::npos;) o.replace(i, 3, "\x80");
    return o;
}

int applyMicro(Microtonal &m, const std::vector<Tok> &toks)
{
    int ret = 0;
    for(auto &t : toks) {
        const char *v = t.v.c_str();
        if(t.k == "en") m.Penabled = atoi(v);
        else if(t.k == "anote") m.PAnote = atoi(v);
        else if(t.k == "afreq") m.PAfreq = strtof(v, 0);
        else if(t.k == "shift") m.Pscaleshift = atoi(v);
        else if(t.k == "first") m.Pfirstkey = atoi(v);
        else if(t.k == "last") m.Plastkey = atoi(v);
        else if(t.k == "mid") m.Pmiddlenote = atoi(v);
        else if(t.k == "mapen") m.Pmappingenabled = atoi(v);
        else if(t.k == "fine") m.Pglobalfinedetune = atoi(v);
        else if(t.k == "inv") m.Pinvertupdown = atoi(v);
        else if(t.k == "invc") m.Pinvertupdowncenter = atoi(v);
        else if(t.k == "tun") ret = m.texttotunings(unbar(t.v).c_str());
        else if(t.k == "map") m.texttomapping(unbar(t.v).c_str());
        else if(t.k == "scl") {
            SclInfo *scl = new SclInfo();
            ret = Microtonal::loadscl(*scl, (dir + "/" + t.v).c_str());
            if(ret == 0) { // the paste_scl port
                memcpy(m.Pname, scl->Pname, sizeof(m.Pname));
                memcpy(m.Pcomment, scl->Pcomment, sizeof(m.Pcomment));
                m.octavesize = scl->octavesize;
                for(int i = 0; i < m.octavesize; ++i) m.octave[i] = scl->octave[i];
            }
            delete scl;
        } else if(t.k == "kbm") {
            KbmInfo *kbm = new KbmInfo();
            ret = Microtonal::loadkbm(*kbm, (dir + "/" + t.v).c_str());
            if(ret == 0) { // the paste_kbm port
                m.Pmapsize = kbm->Pmapsize;
                m.Pfirstkey = kbm->Pfirstkey;
                m.Plastkey = kbm->Plastkey;
                m.Pmiddlenote = kbm->Pmiddlenote;
                m.PAnote = kbm->PAnote;
                m.PAfreq = kbm->PAfreq;
                m.Pmappingenabled = kbm->Pmappingenabled;
                for(int i = 0; i < 128; ++i) m.Pmapping[i] = kbm->Pmapping[i];
            }
            delete kbm;
        }
    }
    return ret;
}

void dumpMicroState(FILE *f, Microtonal &m)
{
    fprintf(f, "name %s|%s\n", m.Pname, m.Pcomment);
    fprintf(f, "par %d %d %d %d", m.Pinvertupdown, m.Pinvertupdowncenter, m.Penabled, m.PAnote);
    putf(f, m.PAfreq);
    fprintf(f, " %d %d %d %d %d %d %d\n", m.Pscaleshift, m.Pfirstkey, m.Plastkey,
            m.Pmiddlenote, m.Pmapsize, m.Pmappingenabled, m.Pglobalfinedetune);
    fprintf(f, "oct %d", m.octavesize);
    for(int i = 0; i < m.octavesize; ++i) {
        fprintf(f, " %d,%u,%u,", m.octave[i].type, m.octave[i].x1, m.octave[i].x2);
        fprintf(f, "%08x", hexf(m.octave[i].tuning_log2));
    }
    fprintf(f, "\nmap");
    for(int i = 0; i < 128; ++i) fprintf(f, " %d", m.Pmapping[i]);
    fprintf(f, "\nlines");
    for(int i = 0; i < m.octavesize; ++i) {
        char line[100] = "-";
        m.tuningtoline(i, line, 100);
        fprintf(f, " %s", line[0] ? line : "-");
    }
    fprintf(f, "\nfreq");
    for(int n = 0; n < 128; ++n) putf(f, m.getnotefreq(n / 12.0f, 0));
    fprintf(f, "\nfreqks");
    for(int ks : {-13, 7})
        for(int n = 30; n < 100; n += 7) putf(f, m.getnotefreq(n / 12.0f, ks));
    fprintf(f, "\n");
}

const char *microSpecs[] = {
    "",
    "fine=90 afreq=432",
    "inv=1 invc=60",
    "inv=1 invc=20",
    "anote=57 afreq=220",
    "en=1 tun=9/8|5/4|4/3|3/2|5/3|15/8|2/1",
    "en=1 tun=9/8|5/4|4/3|3/2|5/3|15/8|2/1 shift=66",
    "en=1 tun=9/8|5/4|4/3|3/2|5/3|15/8|2/1 shift=60 inv=1",
    "en=1 scl=test.scl",
    "en=1 scl=test.scl kbm=test.kbm",
    "en=1 scl=test.scl kbm=test.kbm inv=1",
    "en=1 scl=test.scl kbm=test.kbm shift=70 fine=30",
    "en=1 tun=701.955|1200.0 mapen=1 map=0|x|1|x mid=62 first=40 last=100",
    "en=1 scl=test.scl kbm=test2.kbm",
    "en=1 scl=test.scl kbm=test3.kbm",
    "tun=100.0|abc/2|300.0",
    "tun=|",
    "tun=100.0|-5/3",
    "en=1 tun=3000000/1|7|0.0000001",
    "en=1 tun=150.5%80junk|3/2|1200.0",
    "en=1 tun=0/0|2/0|__4/3__|1200.000001",
    "map=1|2|%80|x|-7|__|5",
    "en=1 scl=missing.scl",
    "en=1 scl=bad.scl",
};

void dumpMicrotonal()
{
    FILE *f = open("microtonal.txt");
    XMLwrapper xml;
    int id = 0;
    for(const char *spec : microSpecs) {
        auto toks = parse(spec);
        Microtonal m(gzip_zero);
        int ret = applyMicro(m, toks);
        fprintf(f, "case %s\nret %d\n", spec, ret);
        dumpMicroState(f, m);
        xml.beginbranch("MICROTONAL", id++);
        m.add2XML(xml);
        xml.endbranch();
    }
    fclose(f);
    // The tunings read back from that file (getfromXML -> apply).
    {
        FILE *x = open("xml_microtonal.xml");
        char *data = xml.getXMLdata();
        fputs(data, x);
        free(data);
        fclose(x);
    }
    XMLwrapper in;
    in.loadXMLfile(dir + "/xml_microtonal.xml");
    FILE *g = open("xml_microtonal_loaded.txt");
    for(int i = 0; i < id; ++i) {
        // the cases whose file carries more than the defaults
        if(!strstr(microSpecs[i], "en=1") && !strstr(microSpecs[i], "inv=1"))
            continue;
        Microtonal m(gzip_zero);
        in.enterbranch("MICROTONAL", i);
        m.getfromXML(in);
        in.exitbranch();
        fprintf(g, "case %d\n", i);
        dumpMicroState(g, m);
    }
    fclose(g);
}

// --------------------------------------------------------------------- XML

void writeXml(XMLwrapper &xml, const char *name)
{
    FILE *x = open(name);
    char *data = xml.getXMLdata();
    fputs(data, x);
    free(data);
    fclose(x);
}

const char *envXmlSpecs[] = {
    "ctor=64,1 loc=0", "ctor=0,0 loc=1", "ctor=0,1 loc=2", "ctor=64,1 loc=3",
    "ctor=0,0 loc=4", "ctor=0,0 loc=5", "ctor=64,1 loc=6", "ctor=0,0 loc=7",
    "ctor=64,0 loc=8", "ctor=0,1 loc=9", "ctor=64,0 loc=10",
    "ctor=64,1 loc=0 free=1 pts=6 sus=3 vals=0,127,90,30,100,0 dts=0,0.05,0.1,0.08,0.06,0.2 rep=1 lin=1",
    "ctor=0,1 loc=2 adt=0.3 ddt=1.7 rdt=0.012345 aval=10 dval=100 sval=3 rval=127 str=99 conv",
};

const char *lfoXmlSpecs[] = {
    "ctor=loc:0", "ctor=loc:1", "ctor=loc:2", "ctor=loc:3", "ctor=loc:4", "ctor=loc:5",
    "ctor=default",
    "ctor=loc:2 freq=13.37 int=99 sp=12 cut=55 type=6 rnd=7 frnd=8 delay=1.23 fin=4.5 fout=0.25 cont=1 num=3 den=7 str=100",
};

const char *ctlXmlSpecs[] = {
    "",
    "bend=-2400 benddown=700 split=1 pan_d=1 fc_d=2 fq_d=3 bw_d=4 mw_d=5 mw_exp=1 expr_rcv=0 fm_rcv=0 vol_rcv=0 sus_rcv=0 rcv=0 auto=0 time=7 thresh=8 ttype=0 port=1 updown=9 prop=1 rate=10 depth=11 rc_d=12 rbw_d=13",
};

void dumpXml()
{
    {
        FILE *f = open("xml_specs.txt");
        for(const char *spec : envXmlSpecs) fprintf(f, "env %s\n", spec);
        for(const char *spec : lfoXmlSpecs) fprintf(f, "lfo %s\n", spec);
        for(const char *spec : ctlXmlSpecs) fprintf(f, "ctl %s\n", spec);
        fclose(f);
    }
    {
        XMLwrapper xml;
        int id = 0;
        for(const char *spec : envXmlSpecs) {
            auto *p = makeEnv(parse(spec));
            xml.beginbranch("ENVELOPE", id++);
            p->add2XML(xml);
            xml.endbranch();
            delete p;
        }
        writeXml(xml, "xml_envelope.xml");
        // also with minimal off: every envelope writes its points
        XMLwrapper full;
        full.minimal = false;
        id = 0;
        for(const char *spec : envXmlSpecs) {
            auto *p = makeEnv(parse(spec));
            full.beginbranch("ENVELOPE", id++);
            p->add2XML(full);
            full.endbranch();
            delete p;
        }
        writeXml(full, "xml_envelope_full.xml");
    }
    {
        XMLwrapper xml;
        int id = 0;
        for(const char *spec : lfoXmlSpecs) {
            auto *p = makeLfo(parse(spec), nullptr);
            xml.beginbranch("LFO", id++);
            p->add2XML(xml);
            xml.endbranch();
            delete p;
        }
        writeXml(xml, "xml_lfo.xml");
    }
    {
        XMLwrapper xml;
        int id = 0;
        SYNTH_T synth;
        for(const char *spec : ctlXmlSpecs) {
            Controller c(synth, nullptr);
            applyCtl(c, parse(spec));
            xml.beginbranch("CONTROLLER", id++);
            c.add2XML(xml);
            xml.endbranch();
        }
        writeXml(xml, "xml_controller.xml");
    }

    // Loading: generated files and the hand-written old-format ones.
    FILE *f = open("xml_loaded.txt");
    struct Load { const char *file, *branch; int n; const char *init; };
    const Load envLoads[] = {
        {"xml_envelope.xml", "ENVELOPE", 13, nullptr},
        {"xml_envelope_full.xml", "ENVELOPE", 13, nullptr},
    };
    for(auto &l : envLoads) {
        XMLwrapper in;
        in.loadXMLfile(dir + "/" + l.file);
        for(int i = 0; i < l.n; ++i) {
            // load into a fresh envelope of the same location
            auto toks = parse(envXmlSpecs[i]);
            auto c = split(get(toks, "ctor", "64,0"), ',');
            EnvelopeParams p(atoi(c[0].c_str()), atoi(c[1].c_str()), nullptr);
            p.init(atoi(get(toks, "loc", "0").c_str()));
            in.enterbranch(l.branch, i);
            p.getfromXML(in);
            in.exitbranch();
            fprintf(f, "%s %d ", l.file, i);
            dumpEnvFields(f, p);
        }
    }
    // old format, version 2.4.1: integer times, dB values converted
    {
        XMLwrapper in;
        in.loadXMLfile(dir + "/envelope_old.xml");
        const int locs[] = {0, 2, 0, 3, 1};
        for(int i = 0; i < 5; ++i) {
            EnvelopeParams p(64, true, nullptr);
            p.init(locs[i]);
            in.enterbranch("ENVELOPE", i);
            p.getfromXML(in);
            in.exitbranch();
            fprintf(f, "envelope_old.xml %d ", i);
            dumpEnvFields(f, p);
        }
    }
    {
        const char *files[] = {"xml_lfo.xml", "lfo_old.xml"};
        const int counts[] = {8, 3};
        for(int k = 0; k < 2; ++k) {
            XMLwrapper in;
            in.loadXMLfile(dir + "/" + files[k]);
            for(int i = 0; i < counts[k]; ++i) {
                LFOParams p(i < 6 ? i : 1, nullptr);
                in.enterbranch("LFO", i);
                p.getfromXML(in);
                in.exitbranch();
                fprintf(f, "%s %d lfo", files[k], i);
                putf(f, p.freq);
                fprintf(f, " %d %d %d %d %d %d", p.Pintensity, p.Pstartphase, p.Pcutoff,
                        p.PLFOtype, p.Prandomness, p.Pfreqrand);
                putf(f, p.delay); putf(f, p.fadein); putf(f, p.fadeout);
                fprintf(f, " %d %d %d %d\n", p.Pcontinous, p.numerator, p.denominator, p.Pstretch);
            }
        }
    }
    {
        XMLwrapper in;
        in.loadXMLfile(dir + "/xml_controller.xml");
        SYNTH_T synth;
        for(int i = 0; i < 2; ++i) {
            Controller c(synth, nullptr);
            in.enterbranch("CONTROLLER", i);
            c.getfromXML(in);
            in.exitbranch();
            fprintf(f, "xml_controller.xml %d ctl %d %d %d %d %d %d %d %d %d %d %d %d %d", i,
                    c.pitchwheel.bendrange, c.pitchwheel.bendrange_down, c.pitchwheel.is_split,
                    c.expression.receive, c.panning.depth, c.filtercutoff.depth,
                    c.filterq.depth, c.bandwidth.depth, c.modwheel.depth,
                    c.modwheel.exponential, c.fmamp.receive, c.volume.receive,
                    c.sustain.receive);
            fprintf(f, " %d %d %d %d %d %d %d %d %d %d %d %d\n", c.portamento.receive,
                    c.portamento.automode, c.portamento.time, c.portamento.pitchthresh,
                    c.portamento.pitchthreshtype, c.portamento.portamento,
                    c.portamento.updowntimestretch, c.portamento.proportional,
                    c.portamento.propRate, c.portamento.propDepth,
                    c.resonancecenter.depth, c.resonancebandwidth.depth);
        }
    }
    fclose(f);
}

} // namespace

int main(int argc, char **argv)
{
    if(argc < 2) {
        fprintf(stderr, "usage: dump_envlfo <fixture-dir>\n");
        return 1;
    }
    dir = argv[1];
    dumpEnvelopes();
    dumpLfos();
    dumpController();
    dumpPortamento();
    dumpMicrotonal();
    dumpXml();
    return 0;
}
