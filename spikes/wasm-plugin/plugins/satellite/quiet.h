// Stands in for the C library's printing and reading, which need files.
// Only code this plugin does not call uses them (reading element sets).
#include <stdio.h>
static inline int sgp4_quiet(...) { return 0; }
#define fprintf sgp4_quiet
#define printf sgp4_quiet
#define scanf sgp4_quiet
#define sscanf sgp4_quiet
