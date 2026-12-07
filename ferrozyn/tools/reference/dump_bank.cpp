// Lists what Zyn's Bank finds under the given root folders: the banks in
// order, then every bank's slots. The port's
// `cargo run --example dump_bank` prints the same text.
//
//   dump_bank root/...
#include "Misc/Bank.h"
#include "Misc/Config.h"
#include "Misc/MiddleWare.h"
#include <cstdio>

// Nio refers to this global; nothing here runs a MiddleWare.
zyn::MiddleWare *middleware = nullptr;

int main(int argc, char **argv)
{
   zyn::Config config;
   for(int i = 0; i < MAX_BANK_ROOT_DIRS; ++i)
      config.cfg.bankRootDirList[i].clear();
   for(int i = 1; i < argc && i <= MAX_BANK_ROOT_DIRS; ++i)
      config.cfg.bankRootDirList[i - 1] = argv[i];
   config.cfg.currentBankDir = "";
   zyn::Bank bank(&config);
   for(size_t i = 0; i < bank.banks.size(); ++i)
      printf("bank %zu %s %s\n", i, bank.banks[i].name.c_str(), bank.banks[i].dir.c_str());
   for(size_t i = 0; i < bank.banks.size(); ++i) {
      std::string dir = bank.banks[i].dir;
      int r = bank.loadbank(dir);
      printf("load %s -> %d msb %d\n", dir.c_str(), r, (int)bank.bank_msb);
      for(int s = 0; s < BANK_SIZE; ++s)
         if(!bank.ins[s].filename.empty())
            printf("  %d %s | %s\n", s, bank.ins[s].name.c_str(), bank.ins[s].filename.c_str());
   }
   return 0;
}
