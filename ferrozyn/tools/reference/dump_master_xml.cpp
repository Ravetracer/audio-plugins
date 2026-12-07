// dump_master_xml -- loads projects (.xmz) through the original C++
// Master::loadXML and writes what it parsed, one "key value" line per value,
// for engine/tests/master_xml.rs. Floats are written as their bit patterns.
//
//   dump_master_xml <outdir> <file.xmz>...
//
// Each project gives <outdir>/<basename without .xmz, spaces as _>.txt.
#include "Misc/Master.h"
#include "Misc/Part.h"
#include "Misc/Microtonal.h"
#include "Misc/Config.h"
#include "Effects/EffectMgr.h"
#include "Params/Controller.h"
#include "DSP/FFTwrapper.h"
#include "globals.h"
#include "Misc/MiddleWare.h"

#include <cstdio>
#include <cstring>
#include <string>

using namespace zyn;

zyn::MiddleWare *middleware = nullptr;

static unsigned bits(float f)
{
   unsigned u;
   memcpy(&u, &f, 4);
   return u;
}

static void effect(FILE *o, const char *pre, EffectMgr *e)
{
   fprintf(o, "%s.type %d\n", pre, e->geteffect());
   if(e->geteffect() == 0)
      return;
   fprintf(o, "%s.preset %d\n", pre, e->getpreset());
   fprintf(o, "%s.pars", pre);
   for(int n = 0; n < 16; ++n)
      fprintf(o, " %d", e->geteffectparrt(n));
   fprintf(o, "\n");
}

static void dump(FILE *o, Master *m)
{
   fprintf(o, "volume 0x%08x\n", bits(m->Volume));
   fprintf(o, "keyshift %d\n", m->Pkeyshift);
   fprintf(o, "nrpn_receive %d\n", (int)m->ctl.NRPN.receive);

   Microtonal &mt = m->microtonal;
   fprintf(o, "micro.enabled %d\n", (int)mt.Penabled);
   fprintf(o, "micro.name %s\n", mt.Pname);
   fprintf(o, "micro.octavesize %d\n", mt.octavesize);
   fprintf(o, "micro.anote %d\n", mt.PAnote);
   fprintf(o, "micro.afreq 0x%08x\n", bits(mt.PAfreq));
   fprintf(o, "micro.finedetune %d\n", mt.Pglobalfinedetune);
   fprintf(o, "micro.invert %d %d\n", (int)mt.Pinvertupdown, mt.Pinvertupdowncenter);
   fprintf(o, "micro.mapsize %d %d\n", mt.Pmapsize, (int)mt.Pmappingenabled);

   for(int p = 0; p < NUM_MIDI_PARTS; ++p) {
      Part *pt = m->part[p];
      fprintf(o, "part%d.enabled %d\n", p, (int)pt->Penabled);
      fprintf(o, "part%d.rcvchn %d\n", p, pt->Prcvchn);
      if(!pt->Penabled)
         continue;
      fprintf(o, "part%d.volume 0x%08x\n", p, bits(pt->Volume));
      fprintf(o, "part%d.gain 0x%08x\n", p, bits(pt->gain));
      fprintf(o, "part%d.panning %d 0x%08x\n", p, pt->Ppanning, bits(pt->panning));
      fprintf(o, "part%d.keys %d %d %d\n", p, pt->Pminkey, pt->Pmaxkey, pt->Pkeyshift);
      fprintf(o, "part%d.velocity %d %d\n", p, pt->Pvelsns, pt->Pveloffs);
      fprintf(o, "part%d.modes %d %d %d\n", p, (int)pt->Pnoteon, (int)pt->Ppolymode,
              (int)pt->Plegatomode);
      fprintf(o, "part%d.limits %d %d\n", p, pt->Pkeylimit, pt->Pvoicelimit);
      fprintf(o, "part%d.kitmode %d %d\n", p, pt->Pkitmode, (int)pt->Pdrummode);
      fprintf(o, "part%d.name %s\n", p, (const char *)pt->Pname);
      fprintf(o, "part%d.kit", p);
      for(int k = 0; k < NUM_KIT_ITEMS; ++k)
         fprintf(o, " %d%d%d%d", (int)pt->kit[k].Penabled, (int)pt->kit[k].Padenabled,
                 (int)pt->kit[k].Psubenabled, (int)pt->kit[k].Ppadenabled);
      fprintf(o, "\n");
      const Controller &c = pt->ctl;
      fprintf(o, "part%d.ctl.pitchwheel %d %d %d\n", p, c.pitchwheel.bendrange,
              c.pitchwheel.bendrange_down, (int)c.pitchwheel.is_split);
      fprintf(o, "part%d.ctl.depths %d %d %d %d %d %d %d\n", p, c.panning.depth,
              c.filtercutoff.depth, c.filterq.depth, c.bandwidth.depth,
              c.modwheel.depth, c.resonancecenter.depth, c.resonancebandwidth.depth);
      fprintf(o, "part%d.ctl.receive %d %d %d %d %d\n", p, (int)c.expression.receive,
              (int)c.fmamp.receive, (int)c.volume.receive, (int)c.sustain.receive,
              (int)c.modwheel.exponential);
      fprintf(o, "part%d.ctl.portamento %d %d %d %d %d %d %d %d %d %d\n", p,
              (int)c.portamento.receive, (int)c.portamento.automode,
              c.portamento.time, c.portamento.pitchthresh,
              (int)c.portamento.pitchthreshtype, (int)c.portamento.portamento,
              c.portamento.updowntimestretch, (int)c.portamento.proportional,
              c.portamento.propRate, c.portamento.propDepth);
      for(int n = 0; n < NUM_PART_EFX; ++n) {
         char pre[32];
         snprintf(pre, sizeof(pre), "part%d.efx%d", p, n);
         effect(o, pre, pt->partefx[n]);
         fprintf(o, "%s.route %d %d\n", pre, pt->Pefxroute[n], (int)pt->Pefxbypass[n]);
      }
   }

   for(int n = 0; n < NUM_SYS_EFX; ++n) {
      char pre[32];
      snprintf(pre, sizeof(pre), "sysefx%d", n);
      effect(o, pre, m->sysefx[n]);
      fprintf(o, "%s.vol", pre);
      for(int p = 0; p < NUM_MIDI_PARTS; ++p)
         fprintf(o, " %d", m->Psysefxvol[n][p]);
      fprintf(o, "\n%s.send", pre);
      for(int t = 0; t < NUM_SYS_EFX; ++t)
         fprintf(o, " %d", m->Psysefxsend[n][t]);
      fprintf(o, "\n");
   }
   for(int n = 0; n < NUM_INS_EFX; ++n) {
      char pre[32];
      snprintf(pre, sizeof(pre), "insefx%d", n);
      fprintf(o, "%s.part %d\n", pre, m->Pinsparts[n]);
      effect(o, pre, m->insefx[n]);
   }
}

int main(int argc, char **argv)
{
   if(argc < 3) {
      fprintf(stderr, "usage: dump_master_xml outdir file.xmz...\n");
      return 2;
   }
   SYNTH_T synth;
   synth.samplerate = 48000;
   synth.buffersize = 256;
   synth.oscilsize  = 1024;
   synth.alias(false);
   Config config;
   config.cfg.SaveFullXml = false;

   for(int i = 2; i < argc; ++i) {
      Master *master = new Master(synth, &config);
      if(master->loadXML(argv[i]) < 0) {
         fprintf(stderr, "cannot load %s\n", argv[i]);
         return 1;
      }
      std::string name = argv[i];
      name = name.substr(name.find_last_of('/') + 1);
      name = name.substr(0, name.rfind(".xmz"));
      for(auto &ch : name)
         if(ch == ' ')
            ch = '_';
      std::string path = std::string(argv[1]) + "/" + name + ".txt";
      FILE *o = fopen(path.c_str(), "w");
      if(!o)
         return 1;
      dump(o, master);
      fclose(o);
      delete master;
   }
   FFT_cleanup();
   return 0;
}
