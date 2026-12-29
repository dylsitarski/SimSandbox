/* What a plugin's C code needs: room for the numbers SimSandbox hands over. */
#define SIMSANDBOX_PLUGIN(ROOM)                                    \
  static double simsandbox_room[ROOM];                             \
  __attribute__((export_name("simsandbox_memory"), used)) double * \
  simsandbox_memory(int n) { return n <= (ROOM) ? simsandbox_room : 0; }
#define EXPORT(name) __attribute__((export_name(#name), used)) void name
