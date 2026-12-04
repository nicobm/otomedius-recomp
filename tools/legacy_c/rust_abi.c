/* rust_abi.c - thin C bridge for the Rust modules.
 *
 * This is the only C code a Rust module needs: it exports the few C macros and
 * globals that cannot be called from Rust directly (argument/return access,
 * the emulated 4 GiB address space and the game directory/logger).  Keep it
 * small and mechanical; the game logic belongs in rust/.
 */
#include "win32.h"

uint32_t oto_arg32(int i) { return arg32(i); }
void oto_ret32(uint32_t v) { RET32(v); }
uint8_t *oto_mem(void) { return MEM; }
const char *oto_game_dir(void) { return win_game_dir(); }
void oto_log_line(const char *msg) { log_printf("%s", msg ? msg : ""); }
