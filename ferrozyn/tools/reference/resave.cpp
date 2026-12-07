// Loads a project (.xmz) or an instrument (.xiz, into part 0) and writes
// the whole master as Zyn saves it (getalldata), as plain XML text. The
// port's `ferrozyn-render --save-xml` must write the same text.
//
//   resave in.xmz|in.xiz out.xml
#include "Misc/Master.h"
#include "Misc/Part.h"
#include "Misc/Config.h"
#include "DSP/FFTwrapper.h"
#include "Misc/MiddleWare.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

// Nio refers to this global; nothing here runs a MiddleWare.
zyn::MiddleWare *middleware = nullptr;

using namespace zyn;

int main(int argc, char **argv)
{
   if(argc != 3) {
      fprintf(stderr, "usage: resave in.xmz|in.xiz out.xml\n");
      return 2;
   }
   std::string in = argv[1];
   SYNTH_T synth;
   synth.samplerate = 48000;
   synth.buffersize = 32;
   synth.oscilsize  = 1024;
   synth.alias(false);
   Config config;
   config.cfg.SaveFullXml = false;
   Master *master = new Master(synth, &config);
   bool xiz = in.size() > 4 && in.compare(in.size() - 4, 4, ".xiz") == 0;
   int r = xiz ? master->part[0]->loadXMLinstrument(in.c_str()) : master->loadXML(in.c_str());
   if(r < 0) {
      fprintf(stderr, "cannot load %s\n", in.c_str());
      return 1;
   }
   master->automate.damaged = 0;
   char *data = nullptr;
   master->getalldata(&data);
   FILE *f = fopen(argv[2], "w");
   if(!f) return 1;
   fputs(data, f);
   fclose(f);
   free(data);
   delete master;
   FFT_cleanup();
   return 0;
}
