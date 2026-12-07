// dump_filterparams -- FilterParams defaults, derived getters and XML
// round trips from the original C++, for tests/filter_params.rs.
//
//   dump_filterparams <fixture dir>
//
// Writes into the fixture dir:
//   params_defaults.txt   the fields after construction, per location
//   params_getters.txt    getter results over a grid (hex float bits)
//   cpp_formant.xml       add2XML of a formant filter (minimal)
//   cpp_analog.xml        add2XML of a moog filter (minimal: no formant part)
//   <file>.fields.txt     the fields getfromXML reads from <file>, for each
//                         XML fixture present (also rust_written.xml)
#include "Misc/MiddleWare.h"
#include "Misc/Util.h"
#include "Misc/XMLwrapper.h"
#include "Params/FilterParams.h"
#include "globals.h"

#include <cstdio>
#include <cstring>
#include <cstdint>
#include <string>

zyn::MiddleWare *middleware = nullptr;

using namespace zyn;

static uint32_t bits(float f) { uint32_t u; memcpy(&u, &f, 4); return u; }

static void dumpFields(const FilterParams &p, FILE *f)
{
    fprintf(f, "Pcategory %u\n", (unsigned)p.Pcategory);
    fprintf(f, "Ptype %u\n", (unsigned)p.Ptype);
    fprintf(f, "Pstages %u\n", (unsigned)p.Pstages);
    fprintf(f, "basefreq %08x\n", bits(p.basefreq));
    fprintf(f, "baseq %08x\n", bits(p.baseq));
    fprintf(f, "freqtracking %08x\n", bits(p.freqtracking));
    fprintf(f, "gain %08x\n", bits(p.gain));
    fprintf(f, "Pnumformants %u\n", (unsigned)p.Pnumformants);
    fprintf(f, "Pformantslowness %u\n", (unsigned)p.Pformantslowness);
    fprintf(f, "Pvowelclearness %u\n", (unsigned)p.Pvowelclearness);
    fprintf(f, "Pcenterfreq %u\n", (unsigned)p.Pcenterfreq);
    fprintf(f, "Poctavesfreq %u\n", (unsigned)p.Poctavesfreq);
    fprintf(f, "Phpf %u\n", (unsigned)p.Phpf);
    fprintf(f, "Plpf %u\n", (unsigned)p.Plpf);
    for(int j = 0; j < FF_MAX_VOWELS; ++j)
        for(int i = 0; i < FF_MAX_FORMANTS; ++i) {
            auto &fm = p.Pvowels[j].formants[i];
            fprintf(f, "vowel %d %d %u %u %u %u\n", j, i, (unsigned)fm.loc,
                    (unsigned)fm.freq, (unsigned)fm.amp, (unsigned)fm.q);
        }
    fprintf(f, "Psequencesize %u\n", (unsigned)p.Psequencesize);
    fprintf(f, "Psequencestretch %u\n", (unsigned)p.Psequencestretch);
    fprintf(f, "Psequencereversed %d\n", (int)p.Psequencereversed);
    for(int i = 0; i < FF_MAX_SEQUENCE; ++i)
        fprintf(f, "seq %d %u\n", i, (unsigned)p.Psequence[i].nvowel);
    fprintf(f, "loc %d\n", p.loc);
}

static void setSource(FilterParams &p, int category)
{
    p.Pcategory = category;
    p.Ptype = 3;
    p.Pstages = 2;
    p.basefreq = 2345.678f;
    p.baseq = 3.21f;
    p.freqtracking = -37.5f;
    p.gain = 4.25f;
    p.Pnumformants = 7;
    p.Pformantslowness = 33;
    p.Pvowelclearness = 99;
    p.Pcenterfreq = 70;
    p.Poctavesfreq = 50;
    p.Phpf = 12;
    p.Plpf = 100;
    for(int j = 0; j < FF_MAX_VOWELS; ++j)
        for(int i = 0; i < FF_MAX_FORMANTS; ++i) {
            p.Pvowels[j].formants[i].freq = (i * 13 + j * 29) % 128;
            p.Pvowels[j].formants[i].amp = (i * 7 + j * 3 + 50) % 128;
            p.Pvowels[j].formants[i].q = (i * 11 + j * 17) % 128;
        }
    p.Psequencesize = 6;
    p.Psequencestretch = 77;
    p.Psequencereversed = true;
    for(int i = 0; i < FF_MAX_SEQUENCE; ++i)
        p.Psequence[i].nvowel = (i * 5) % FF_MAX_VOWELS;
}

static void writeXml(const FilterParams &pc, const std::string &path)
{
    FilterParams &p = const_cast<FilterParams &>(pc);
    XMLwrapper xml;
    xml.beginbranch("FILTER");
    p.add2XML(xml);
    xml.endbranch();
    xml.saveXMLfile(path, 0);
}

static void readXml(const std::string &dir, const char *name)
{
    std::string path = dir + "/" + name;
    FILE *test = fopen(path.c_str(), "r");
    if(!test)
        return;
    fclose(test);
    sprng(0x1234);
    FilterParams p(in_effect);
    XMLwrapper xml;
    if(xml.loadXMLfile(path) < 0) {
        fprintf(stderr, "cannot load %s\n", path.c_str());
        exit(1);
    }
    if(!xml.enterbranch("FILTER")) {
        fprintf(stderr, "no FILTER in %s\n", path.c_str());
        exit(1);
    }
    p.getfromXML(xml);
    xml.exitbranch();
    FILE *f = fopen((path + ".fields.txt").c_str(), "w");
    dumpFields(p, f);
    fclose(f);
}

int main(int argc, char **argv)
{
    if(argc < 2) {
        fprintf(stderr, "usage: dump_filterparams <fixture dir>\n");
        return 1;
    }
    const std::string dir = argv[1];

    // ---- defaults
    {
        FILE *f = fopen((dir + "/params_defaults.txt").c_str(), "w");
        const int locs[] = {ad_global_filter, ad_voice_filter, sub_filter, in_effect};
        for(int loc : locs) {
            sprng(0x1234);
            FilterParams p(loc);
            fprintf(f, "== loc %d\n", loc);
            dumpFields(p, f);
        }
        sprng(0x1234);
        FilterParams e(1, 90, 30, ad_global_filter);
        fprintf(f, "== explicit\n");
        dumpFields(e, f);
        e.updateLoc(dynfilter_3);
        fprintf(f, "== dynfilter_3\n");
        dumpFields(e, f);
        e.updateLoc(dynfilter_4);
        e.defaults();
        fprintf(f, "== dynfilter_4 defaults\n");
        dumpFields(e, f);
        fclose(f);
    }

    // ---- getters
    {
        FILE *f = fopen((dir + "/params_getters.txt").c_str(), "w");
        sprng(0x1234);
        FilterParams p(in_effect);
        const float freqs[] = {31.25f, 100.0f, 440.0f, 1000.0f, 1234.5f, 8000.0f, 30313.21f, 32000.0f};
        for(float fr : freqs) {
            p.basefreq = fr;
            fprintf(f, "getfreq %08x %08x\n", bits(fr), bits(p.getfreq()));
        }
        for(int v = 0; v < 128; v += 3) {
            fprintf(f, "baseqFromOldPq %d %08x\n", v, bits(FilterParams::baseqFromOldPq(v)));
            fprintf(f, "gainFromOldPgain %d %08x\n", v, bits(FilterParams::gainFromOldPgain(v)));
            fprintf(f, "basefreqFromOldPreq %d %08x\n", v, bits(FilterParams::basefreqFromOldPreq(v)));
            fprintf(f, "getformantamp %d %08x\n", v, bits(p.getformantamp(v)));
            fprintf(f, "getformantq %d %08x\n", v, bits(p.getformantq(v)));
        }
        const int cs[] = {0, 32, 64, 100, 127}, os[] = {0, 40, 64, 127};
        for(int c : cs)
            for(int o : os) {
                p.Pcenterfreq = c;
                p.Poctavesfreq = o;
                fprintf(f, "getcenterfreq %d %d %08x\n", c, o, bits(p.getcenterfreq()));
                fprintf(f, "getoctavesfreq %d %d %08x\n", c, o, bits(p.getoctavesfreq()));
                for(int v = 0; v < 128; v += 18)
                    fprintf(f, "getformantfreq %d %d %d %08x\n", c, o, v, bits(p.getformantfreq(v)));
                const float xs[] = {-0.5f, 0.0f, 0.25f, 0.5f, 1.0f, 1.5f};
                for(float x : xs)
                    fprintf(f, "getfreqx %d %d %08x %08x\n", c, o, bits(x), bits(p.getfreqx(x)));
                for(float fr : freqs)
                    fprintf(f, "getfreqpos %d %d %08x %08x\n", c, o, bits(fr), bits(p.getfreqpos(fr)));
            }
        const float notes[] = {27.5f, 110.0f, 261.6f, 440.0f, 1760.0f, 4186.0f};
        const float tracks[] = {-100.0f, -37.5f, 0.0f, 50.0f, 100.0f};
        for(float t : tracks)
            for(float n : notes) {
                p.freqtracking = t;
                fprintf(f, "getfreqtracking %08x %08x %08x\n", bits(t), bits(n), bits(p.getfreqtracking(n)));
            }
        fclose(f);
    }

    // ---- XML written by C++
    {
        sprng(0x4321);
        FilterParams p(ad_voice_filter);
        setSource(p, 1);
        writeXml(p, dir + "/cpp_formant.xml");
        setSource(p, 3);
        writeXml(p, dir + "/cpp_analog.xml");
    }

    // ---- XML read by C++
    const char *files[] = {"cpp_formant.xml", "cpp_analog.xml", "legacy_2_4_1.xml",
                           "legacy_2_4_1_real.xml", "v3_0_3.xml", "rust_written.xml"};
    for(const char *name : files)
        readXml(dir, name);
    return 0;
}
