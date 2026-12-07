// zynrender -- renders notes through the original C++ ZynAddSubFX engine.
//
// The reference the Rust port is compared against. Built by
// tools/build-reference.sh against the headless engine in build-reference/.
//
//   zynrender out.wav [--xiz file | --xmz file] [--rate 48000] [--buffer 256]
//             [--oscil 1024] [--seconds 4] [--seed N]
//             [--note key,vel,on_s,off_s]... [--midi t_s,status,d1,d2]...
//             [--osc t_s,path,type,value]... [--host N]
//
// --midi sends a raw MIDI message the way the plugin (ZynAddSubFX::run)
// does; --host N renders in host blocks of N frames through
// GetAudioOutSamples, split at the events like the plugin. --osc writes a
// parameter through Master's port tree (type i, f, T, F, s or S), with the
// replies dropped: the renderer runs no MiddleWare and no user interface.
//
// Events are applied at the start of the block they fall into, the same
// quantisation the Rust renderer uses. Output: stereo 32-bit float WAV.
#include "Misc/Master.h"
#include "Misc/Part.h"
#include "Params/PADnoteParameters.h"
#include "Params/ADnoteParameters.h"
#include "Synth/OscilGen.h"
#include "Misc/Config.h"
#include "Misc/Util.h"
#include "DSP/FFTwrapper.h"
#include "globals.h"
#include "Misc/MiddleWare.h"
#include <rtosc/rtosc.h>
#include <rtosc/ports.h>

#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>
#include <algorithm>
#include <array>

using namespace zyn;

// Nio refers to this global; the renderer runs no MiddleWare.
zyn::MiddleWare *middleware = nullptr;

namespace {

struct Event {
   long sample;
   unsigned char msg[3];
   std::vector<char> osc; // an OSC message instead of MIDI when not empty
};

// Port dispatch data that drops every reply and broadcast.
struct Sink : public rtosc::RtData {
   char buf[1024];
   explicit Sink(void *o) {
      memset(buf, 0, sizeof(buf));
      loc = buf;
      loc_size = sizeof(buf);
      obj = o;
      matches = 0;
   }
   void reply(const char *, const char *, ...) override {}
   void replyArray(const char *, const char *, rtosc_arg_t *) override {}
   void reply(const char *) override {}
   void broadcast(const char *, const char *, ...) override {}
   void broadcastArray(const char *, const char *, rtosc_arg_t *) override {}
   void broadcast(const char *) override {}
   // MiddleWare passes a chained message on to the realtime side.
   std::vector<std::vector<char>> chained;
   void chain(const char *path, const char *args, ...) override {
      std::vector<char> b(4096);
      va_list va;
      va_start(va, args);
      size_t n = rtosc_vmessage(b.data(), b.size(), path, args, va);
      va_end(va);
      b.resize(n);
      chained.push_back(b);
   }
   void chain(const char *) override {}
   void chainArray(const char *, const char *, rtosc_arg_t *) override {}
   void forward(const char *) override {}
};

static void applyOsc(Master *master, const std::vector<char> &m);
static void dispatch(Master *master, const unsigned char *m);
static void loadProgram(Master *master, int npart, const char *file, const char *name);

static void apply(Master *master, const Event &e)
{
   if(e.osc.empty())
      dispatch(master, e.msg);
   else if(!strcmp(e.osc.data(), "/#program"))
      loadProgram(master, rtosc_argument(e.osc.data(), 0).i,
                  rtosc_argument(e.osc.data(), 1).s, rtosc_argument(e.osc.data(), 2).s);
   else
      applyOsc(master, e.osc);
   // A binding learned or changed marks the slots damaged, which the next
   // AudioOut would announce through bToU (null here).
   master->automate.damaged = 0;
}

// What MiddleWare does with the non-realtime ports (handleOscil,
// handlePad): dispatch the rest of the path on the object itself.
static bool applyNonRt(Master *master, const char *msg)
{
   int p, k, v, n = 0;
   Sink d(nullptr);
   d.message = msg;
   if(sscanf(msg, "/part%d/kit%d/adpars/VoicePar%d/%n", &p, &k, &v, &n) == 3 && n) {
      ADnoteParameters *ad = master->part[p]->kit[k].adpars;
      const char *rest = msg + n;
      OscilGen *o = nullptr;
      if(ad && !strncmp(rest, "OscilSmp/", 9)) o = ad->VoicePar[v].OscilGn, rest += 9;
      else if(ad && !strncmp(rest, "FMSmp/", 6)) o = ad->VoicePar[v].FmGn, rest += 6;
      if(!o) return false;
      d.obj = o;
      memcpy(d.buf, msg, rest - msg);
      OscilGen::non_realtime_ports.dispatch(rest, d, false);
      for(auto &c : d.chained) {
         Sink r(master);
         Master::ports.dispatch(c.data(), r, true);
      }
      return d.matches;
   }
   if(sscanf(msg, "/part%d/kit%d/padpars/%n", &p, &k, &n) == 2 && n) {
      PADnoteParameters *pad = master->part[p]->kit[k].padpars;
      if(!pad) return false;
      d.obj = pad;
      memcpy(d.buf, msg, n);
      PADnoteParameters::non_realtime_ports.dispatch(msg + n, d, false);
      for(auto &c : d.chained) {
         Sink r(master);
         Master::ports.dispatch(c.data(), r, true);
      }
      return d.matches;
   }
   return false;
}

static void applyOsc(Master *master, const std::vector<char> &m)
{
   Sink d(master);
   Master::ports.dispatch(m.data(), d, true);
   if(!d.matches && !applyNonRt(master, m.data()))
      fprintf(stderr, "no port %s\n", m.data());
}

// The MIDI dispatch of the plugin (ZynAddSubFX::run), bank select left out.
static void dispatch(Master *master, const unsigned char *m)
{
   const char chan = m[0] & 0x0F;
   switch(m[0] & 0xF0) {
      case 0x80: master->noteOff(chan, (note_t)m[1]); break;
      case 0x90: master->noteOn(chan, (note_t)m[1], (char)m[2]); break;
      case 0xA0: master->polyphonicAftertouch(chan, (note_t)m[1], (char)m[2]); break;
      case 0xB0:
         if(m[1] != 0 && m[1] != 32)
            master->setController(chan, m[1], m[2]);
         break;
      case 0xE0:
         master->setController(chan, C_pitchwheel, ((m[2] << 7) | m[1]) - 8192);
         break;
   }
}

void put32(FILE *f, uint32_t v) { fwrite(&v, 4, 1, f); }
void put16(FILE *f, uint16_t v) { fwrite(&v, 2, 1, f); }

bool writeWav(const char *path, const std::vector<float> &l,
              const std::vector<float> &r, unsigned rate)
{
   FILE *f = fopen(path, "wb");
   if(!f)
      return false;
   const uint32_t frames = (uint32_t)l.size();
   const uint32_t bytes  = frames * 2 * 4;
   fwrite("RIFF", 1, 4, f); put32(f, 36 + bytes); fwrite("WAVE", 1, 4, f);
   fwrite("fmt ", 1, 4, f); put32(f, 16); put16(f, 3); put16(f, 2);
   put32(f, rate); put32(f, rate * 8); put16(f, 8); put16(f, 32);
   fwrite("data", 1, 4, f); put32(f, bytes);
   for(uint32_t i = 0; i < frames; ++i) {
      fwrite(&l[i], 4, 1, f);
      fwrite(&r[i], 4, 1, f);
   }
   fclose(f);
   return true;
}

[[noreturn]] void usage()
{
   fprintf(stderr,
           "usage: zynrender out.wav [--xiz f | --xmz f] [--rate N] [--buffer N]\n"
           "                 [--oscil N] [--seconds S] [--seed N]\n"
           "                 [--note key,vel,on_s,off_s]... [--midi t_s,status,d1,d2]...\n"
           "                 [--host N]\n");
   exit(2);
}

} // namespace

// Part::applyparameters with a single generator thread: the multi-threaded
// PADsynth sample generator is not deterministic.
static void applyparameters1(Part *p)
{
   for(int n = 0; n < NUM_KIT_ITEMS; ++n)
      if(p->kit[n].Ppadenabled && p->kit[n].padpars)
         p->kit[n].padpars->applyparameters([] { return false; }, 1);
}

// MiddleWare's setprogram done synchronously: loadPart builds the part
// (one generator thread), the master swaps it in with /load-part, and the
// part is named after the bank slot.
namespace {
unsigned g_seed = 0x1234;
void loadProgram(Master *master, int npart, const char *file, const char *name)
{
   static const int gzip = 0, interpolation = 0;
   Part *p = new Part(*master->memory, master->synth, master->time, master->sync,
                      gzip, interpolation, &master->microtonal, master->fft,
                      &master->watcher, ("/part" + std::to_string(npart) + "/").c_str());
   p->partno  = npart % NUM_MIDI_CHANNELS;
   p->Prcvchn = npart % NUM_MIDI_CHANNELS;
   if(p->loadXMLinstrument(file))
      fprintf(stderr, "Warning: failed to load part<%s>!\n", file);
   sprng(g_seed); // as for --xiz: seeded before the PADsynth wavetables
   applyparameters1(p);
   char buf[256];
   size_t n = rtosc_message(buf, sizeof(buf), "/load-part", "ib", npart, sizeof(Part *), &p);
   applyOsc(master, std::vector<char>(buf, buf + n));
   n = rtosc_message(buf, sizeof(buf), ("/part" + std::to_string(npart) + "/Pname").c_str(), "s", name);
   applyOsc(master, std::vector<char>(buf, buf + n));
   // The draws a load makes are not reproduced by the port (as for --xiz).
   sprng(g_seed);
}
} // namespace

int main(int argc, char **argv)
{
   if(argc < 2)
      usage();
   const char *out = argv[1];
   std::string xiz, xmz;
   unsigned rate = 48000;
   int buffer = 256, oscil = 1024;
   double seconds = 4.0;
   unsigned seed = 0x1234;
   std::vector<std::array<double, 4>> notes;
   std::vector<std::pair<double, std::array<unsigned char, 3>>> midi;
   std::vector<std::pair<double, std::vector<char>>> osc;
   long host = 0;

   for(int i = 2; i < argc; ++i) {
      std::string a = argv[i];
      auto next = [&]() -> const char * {
         if(i + 1 >= argc) usage();
         return argv[++i];
      };
      if(a == "--xiz") xiz = next();
      else if(a == "--xmz") xmz = next();
      else if(a == "--rate") rate = (unsigned)atoi(next());
      else if(a == "--buffer") buffer = atoi(next());
      else if(a == "--oscil") oscil = atoi(next());
      else if(a == "--seconds") seconds = atof(next());
      else if(a == "--seed") g_seed = seed = (unsigned)strtoul(next(), nullptr, 0);
      else if(a == "--note") {
         std::array<double, 4> n{};
         if(sscanf(next(), "%lf,%lf,%lf,%lf", &n[0], &n[1], &n[2], &n[3]) != 4)
            usage();
         notes.push_back(n);
      }
      else if(a == "--midi") {
         double t;
         unsigned st, d1, d2;
         if(sscanf(next(), "%lf,%i,%i,%i", &t, &st, &d1, &d2) != 4)
            usage();
         midi.push_back({t, {(unsigned char)st, (unsigned char)d1, (unsigned char)d2}});
      }
      else if(a == "--osc") {
         std::string arg = next();
         size_t c1 = arg.find(','), c2 = arg.find(',', c1 + 1);
         if(c1 == std::string::npos || c2 == std::string::npos)
            usage();
         size_t c3 = arg.find(',', c2 + 1);
         double t = atof(arg.substr(0, c1).c_str());
         std::string path = arg.substr(c1 + 1, c2 - c1 - 1);
         std::string type = arg.substr(c2 + 1, c3 == std::string::npos ? std::string::npos : c3 - c2 - 1);
         std::string val = c3 == std::string::npos ? "" : arg.substr(c3 + 1);
         std::vector<char> buf(2048);
         size_t n = 0;
         if(type == "i") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "i", atoi(val.c_str()));
         else if(type == "f") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "f", (float)atof(val.c_str()));
         else if(type == "T") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "T");
         else if(type == "F") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "F");
         else if(type == "s") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "s", val.c_str());
         else if(type == "S") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "S", val.c_str());
         else if(type == "-") n = rtosc_message(buf.data(), buf.size(), path.c_str(), "");
         if(!n)
            usage();
         buf.resize(n);
         osc.push_back({t, buf});
      }
      else if(a == "--program") {
         // t_s,part,file[,name]
         std::string arg = next();
         size_t c1 = arg.find(','), c2 = arg.find(',', c1 + 1);
         if(c1 == std::string::npos || c2 == std::string::npos)
            usage();
         size_t c3 = arg.find(',', c2 + 1);
         double t = atof(arg.substr(0, c1).c_str());
         int part = atoi(arg.substr(c1 + 1, c2 - c1 - 1).c_str());
         std::string file = arg.substr(c2 + 1, c3 == std::string::npos ? std::string::npos : c3 - c2 - 1);
         std::string name = c3 == std::string::npos ? "" : arg.substr(c3 + 1);
         std::vector<char> buf(2048);
         size_t n = rtosc_message(buf.data(), buf.size(), "/#program", "iss", part, file.c_str(), name.c_str());
         buf.resize(n);
         osc.push_back({t, buf});
      }
      else if(a == "--host") host = atoi(next());
      else usage();
   }
   if(notes.empty())
      notes.push_back({60, 100, 0.0, 1.0});

   sprng(seed);

   SYNTH_T synth;
   synth.samplerate = rate;
   synth.buffersize = buffer;
   synth.oscilsize  = oscil;
   synth.alias(false);

   Config config;
   config.cfg.SaveFullXml = false;
   Master *master = new Master(synth, &config);
   // The automation manager writes through applyOscEvent, whose replies go
   // to bToU; here its messages take the same way as --osc.
   master->automate.backend = [master](const char *msg) {
      std::vector<char> m(msg, msg + rtosc_message_length(msg, -1));
      applyOsc(master, m);
   };

   if(!xmz.empty()) {
      if(master->loadXML(xmz.c_str()) < 0) {
         fprintf(stderr, "cannot load %s\n", xmz.c_str());
         return 1;
      }
      // loadXML marks the MIDI learn slots damaged, and the next AudioOut
      // would announce that to a user interface through bToU, which is
      // null here.
      master->automate.damaged = 0;
      // Seed before the PADsynth wavetables are built and before the
      // effects are created: both draw from the generator, and the draws
      // made while loading are not reproduced. One thread, so the
      // wavetables are deterministic.
      sprng(seed);
      for(int i = 0; i < NUM_MIDI_PARTS; ++i)
         applyparameters1(master->part[i]);
      sprng(seed);
      master->initialize_rt();
   } else if(!xiz.empty()) {
      Part *p = master->part[0];
      if(p->loadXMLinstrument(xiz.c_str()) < 0) {
         fprintf(stderr, "cannot load %s\n", xiz.c_str());
         return 1;
      }
      sprng(seed); // see above
      applyparameters1(p);
      sprng(seed);
      p->initialize_rt();
   }

   std::vector<Event> events;
   for(auto &n : notes) {
      events.push_back({(long)(n[2] * rate), {0x90, (unsigned char)n[0], (unsigned char)n[1]}, {}});
      events.push_back({(long)(n[3] * rate), {0x80, (unsigned char)n[0], 0}, {}});
   }
   for(auto &m : midi)
      events.push_back({(long)(m.first * rate), {m.second[0], m.second[1], m.second[2]}, {}});
   for(auto &o : osc)
      events.push_back({(long)(o.first * rate), {0, 0, 0}, o.second});
   std::stable_sort(events.begin(), events.end(),
                    [](const Event &a, const Event &b) { return a.sample < b.sample; });

   // Re-seed after construction and loading: the draws those make depend on
   // allocation details the port does not reproduce, and nothing audible
   // depends on the generator's state at startup.
   sprng(seed);

   const long total = (long)(seconds * rate);
   std::vector<float> L, R;
   L.reserve(total + buffer);
   R.reserve(total + buffer);
   std::vector<float> bl(buffer), br(buffer);
   size_t ev = 0;
   if(host > 0) {
      L.assign(total + host, 0.0f);
      R.assign(total + host, 0.0f);
      for(long pos = 0; pos < total; pos += host) {
         long framesOffset = 0;
         while(ev < events.size() && events[ev].sample < pos + host) {
            long frame = events[ev].sample - pos;
            if(frame < 0) frame = 0;
            if(frame > framesOffset) {
               master->GetAudioOutSamples(frame - framesOffset, rate,
                                          &L[pos + framesOffset], &R[pos + framesOffset]);
               framesOffset = frame;
            }
            apply(master, events[ev++]);
         }
         master->GetAudioOutSamples(host - framesOffset, rate,
                                    &L[pos + framesOffset], &R[pos + framesOffset]);
      }
   } else {
      for(long pos = 0; pos < total; pos += buffer) {
         while(ev < events.size() && events[ev].sample < pos + buffer)
            apply(master, events[ev++]);
         master->AudioOut(bl.data(), br.data());
         L.insert(L.end(), bl.begin(), bl.end());
         R.insert(R.end(), br.begin(), br.end());
      }
   }
   L.resize(total);
   R.resize(total);

   delete master;
   FFT_cleanup();
   return writeWav(out, L, R, rate) ? 0 : 1;
}
