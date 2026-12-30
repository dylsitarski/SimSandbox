/* SimSandbox plugins in C or C++: contract 1 (ADR 0123).
 *
 *   #include "simsandbox_plugin.h"
 *   SIMSANDBOX_BLOCK(spring)
 *   void spring_init(const call *c)    { c->x[0] = c->p[2]; c->x[1] = 0; }
 *   void spring_rhs(const call *c)     { c->dx[0] = c->x[1];
 *                                        c->dx[1] = c->u[0] - c->p[0]*c->x[0] - c->p[1]*c->x[1]; }
 *   void spring_outputs(const call *c) { c->y[0] = c->x[0]; }
 *
 * plugin.json says what each number is; the lists are in its order. A
 * block needs the functions of its kind only:
 *
 *   states, no method   init, rhs, outputs   solved by SimSandbox
 *   states, a method    init, step, outputs  steps itself: x at t to x at t + dt
 *   no states           outputs
 *
 * Keep nothing between calls in variables of your own: SimSandbox saves and
 * rewinds x only, unless plugin.json says "memory": "saved".
 *
 *   clang --target=wasm32 -O2 -nostdlib -nostartfiles -Wl,--no-entry \
 *         -Wl,--gc-sections -Wl,--strip-all spring.c -o spring.wasm
 */
#ifndef SIMSANDBOX_PLUGIN_H
#define SIMSANDBOX_PLUGIN_H

#ifdef __cplusplus
extern "C" {
#endif

typedef unsigned int simsandbox_u32;
typedef unsigned long long simsandbox_u64;

/* What a function is given. Later versions add fields at the end only. */
typedef struct simsandbox_call {
  simsandbox_u32 size;     /* of this structure, in bytes, as given */
  const char *failure;     /* set by simsandbox_fail */
  double t;                /* the time, in seconds */
  double dt;               /* step: how far to go */
  simsandbox_u64 step;     /* step: steps taken before this one */
  simsandbox_u64 stream;   /* step: the block's random stream */
  const double *p;         /* parameters */
  const double *u;         /* inputs */
  double *x;               /* states: written by init and step, else read */
  double *dx;              /* rhs: write their rates here */
  double *y;               /* outputs: write them here */
  simsandbox_u32 n_p, n_u, n_x, n_y; /* the lists' lengths */
} simsandbox_call;

#ifndef SIMSANDBOX_NO_SHORT_NAMES
typedef simsandbox_call call;
#endif

#define SIMSANDBOX_EXPORT(name) __attribute__((export_name(#name), used))

/* Room for the call and its lists, in doubles; define more before
 * including this if SimSandbox says so. */
#ifndef SIMSANDBOX_ROOM
#define SIMSANDBOX_ROOM 1024
#endif

SIMSANDBOX_EXPORT(simsandbox_memory) __attribute__((weak))
void *simsandbox_memory(simsandbox_u32 bytes) {
  static double room[SIMSANDBOX_ROOM];
  return bytes <= sizeof room ? room : 0;
}

/* Declares a block's functions; define those its kind needs. */
#define SIMSANDBOX_BLOCK(name)                                                         \
  __attribute__((export_name(#name "_init"))) void name##_init(const simsandbox_call *c);       \
  __attribute__((export_name(#name "_rhs"))) void name##_rhs(const simsandbox_call *c);         \
  __attribute__((export_name(#name "_step"))) void name##_step(const simsandbox_call *c);       \
  __attribute__((export_name(#name "_outputs"))) void name##_outputs(const simsandbox_call *c);

/* The step fails, giving this reason; return after it. */
static inline void simsandbox_fail(const simsandbox_call *c, const char *reason) {
  ((simsandbox_call *)c)->failure = reason;
}

/* Random numbers for step: the same for the same block, step, id (which
 * agent, cell or sample) and purpose (which draw), so that a run, rewound,
 * draws them again. They are SimSandbox's own. */
static inline simsandbox_u64 simsandbox_mix(simsandbox_u64 z) {
  z += 0x9E3779B97F4A7C15ull;
  z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ull;
  z = (z ^ (z >> 27)) * 0x94D049BB133111EBull;
  return z ^ (z >> 31);
}

/* 64 random bits. */
static inline simsandbox_u64 simsandbox_bits(const simsandbox_call *c, simsandbox_u64 id,
                                             simsandbox_u64 purpose) {
  simsandbox_u64 at = simsandbox_mix(simsandbox_mix(c->stream ^ simsandbox_mix(c->step)) ^
                                     simsandbox_mix(id ^ 0x5851F42D4C957F2Dull));
  return simsandbox_mix(at ^ simsandbox_mix(purpose + 0x2545F4914F6CDD1Dull));
}

/* Uniform from 0 to 1, 1 excluded. */
static inline double simsandbox_unit(const simsandbox_call *c, simsandbox_u64 id,
                                     simsandbox_u64 purpose) {
  return (double)(simsandbox_bits(c, id, purpose) >> 11) / 9007199254740992.0;
}

/* A whole number from 0 to n, n excluded (0 if n is 0). */
static inline simsandbox_u32 simsandbox_below(const simsandbox_call *c, simsandbox_u64 id,
                                              simsandbox_u64 purpose, simsandbox_u32 n) {
  simsandbox_u64 b = simsandbox_bits(c, id, purpose);
  return (simsandbox_u32)(((b >> 32) * n + (((b & 0xFFFFFFFFull) * n) >> 32)) >> 32);
}

#ifdef __cplusplus
}
#endif
#endif
