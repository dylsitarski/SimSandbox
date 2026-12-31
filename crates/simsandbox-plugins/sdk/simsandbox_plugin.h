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
 * A view is one function, which draws a picture of recorded signals:
 *
 *   SIMSANDBOX_VIEW(ball)
 *   void ball_draw(const call *c) {
 *     const view *v = c->view;
 *     const double *x = simsandbox_signal(c, 0, 0);
 *     colour red = {0.9, 0.3, 0.2, 1};
 *     simsandbox_disc(c, red, v->width / 2 + 100 * x[v->n - 1], v->height / 2, 8);
 *   }
 *
 * To build, with a clang that has a C library for WebAssembly:
 *
 *   clang --target=wasm32-wasi -O2 -s -mexec-model=reactor -Wl,--stack-first \
 *         spring.c -o spring.wasm
 *
 * or, on any system, after `python -m pip install ziglang`:
 *
 *   python -m ziglang cc --target=wasm32-wasi -O2 -s -mexec-model=reactor \
 *         spring.c -o spring.wasm
 *
 * What it prints goes nowhere. `simsandbox plugin new FOLDER` makes a
 * plugin to start from.
 */
#ifndef SIMSANDBOX_PLUGIN_H
#define SIMSANDBOX_PLUGIN_H

#ifdef __cplusplus
extern "C" {
#endif

typedef unsigned int simsandbox_u32;
typedef unsigned long long simsandbox_u64;

/* A colour as screens take it: red, green, blue and opacity, 0 to 1. */
typedef struct simsandbox_colour {
  double r, g, b, a;
} simsandbox_colour;

/* What a view's draw function is given. Lengths are in points, x to the
 * right and y down from the area's top left corner. */
typedef struct simsandbox_view {
  simsandbox_u32 size;     /* of this structure, in bytes, as given */
  simsandbox_u32 dark;     /* whether the background is dark */
  double width, height;    /* the area to draw in */
  double right[3];         /* where the axes x, y, z of space lie on screen, as */
  double up[3];            /* the view is turned ("camera": true): a point p is */
  double toward[3];        /* p.right to the right, p.up up, p.toward nearer */
  double zoom;             /* 1 unless zoomed: multiply lengths by it */
  simsandbox_colour text;  /* readable on the background */
  simsandbox_u32 n;        /* samples of each signal, 1 or more */
  simsandbox_u32 n_slots;
  const simsandbox_u32 *counts; /* signals in each slot */
  const double *t;         /* the samples' times */
  const double *signals;   /* see simsandbox_signal */
  double *picture;         /* written by the functions below */
  simsandbox_u32 room, drawn;
} simsandbox_view;

/* What a function is given. Later versions add fields at the end only. */
typedef struct simsandbox_call {
  simsandbox_u32 size;     /* of this structure, in bytes, as given */
  const char *failure;     /* set by simsandbox_fail */
  double t;                /* the time, in seconds */
  double dt;               /* step: how far to go */
  simsandbox_u64 step;     /* step: steps taken before this one */
  simsandbox_u64 stream;   /* step: the block's random stream */
  const double *p;         /* parameters; a view's style */
  const double *u;         /* inputs */
  double *x;               /* states: written by init and step, else read */
  double *dx;              /* rhs: write their rates here */
  double *y;               /* outputs: write them here */
  simsandbox_u32 n_p, n_u, n_x, n_y; /* the lists' lengths */
  simsandbox_view *view;   /* draw only */
} simsandbox_call;

#ifndef SIMSANDBOX_NO_SHORT_NAMES
typedef simsandbox_call call;
typedef simsandbox_view view;
typedef simsandbox_colour colour;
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

/* Declares a view's function. */
#define SIMSANDBOX_VIEW(name) \
  __attribute__((export_name(#name "_draw"))) void name##_draw(const simsandbox_call *c);

/* The step, or the picture, fails, giving this reason; return after it. */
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

/* The samples, n of them, oldest first, of the k-th signal in a slot
 * (both from 0, slots in plugin.json's order); 0 if there is none. A value
 * may be NaN. */
static inline const double *simsandbox_signal(const simsandbox_call *c, simsandbox_u32 slot,
                                              simsandbox_u32 k) {
  const simsandbox_view *v = c->view;
  simsandbox_u32 before = 0;
  if (slot >= v->n_slots || k >= v->counts[slot]) return 0;
  for (simsandbox_u32 s = 0; s < slot; s++) before += v->counts[s];
  return v->signals + (simsandbox_u64)(before + k) * v->n;
}

/* Room in the picture for one shape: its kind, its colour and `more`
 * numbers, where to write which is returned; 0 if it is full, which the
 * view then says. */
static inline double *simsandbox_shape(const simsandbox_call *c, double kind, simsandbox_colour k,
                                       simsandbox_u32 more) {
  simsandbox_view *v = c->view;
  simsandbox_u32 at = v->drawn;
  double *s = v->picture + at;
  if (at > v->room || v->room - at < 5 || v->room - at - 5 < more) {
    v->drawn = v->room + 1;
    return 0;
  }
  v->drawn = at + 5 + more;
  s[0] = kind;
  s[1] = k.r;
  s[2] = k.g;
  s[3] = k.b;
  s[4] = k.a;
  return s + 5;
}

/* A line through n points, x and y of each in turn. What is drawn later
 * lies over it. A point that is not finite leaves a gap. */
static inline void simsandbox_line(const simsandbox_call *c, simsandbox_colour k, double width,
                                   simsandbox_u32 n, const double *xy) {
  double *s = n > 0x7FFFFFF ? 0 : simsandbox_shape(c, 1, k, 2 + 2 * n);
  if (!s) return;
  s[0] = width;
  s[1] = n;
  for (simsandbox_u32 i = 0; i < 2 * n; i++) s[2 + i] = xy[i];
}

/* A filled shape with n corners, x and y of each in turn. It must be
 * convex: cut others into triangles. */
static inline void simsandbox_fill(const simsandbox_call *c, simsandbox_colour k, simsandbox_u32 n,
                                   const double *xy) {
  double *s = n > 0x7FFFFFF ? 0 : simsandbox_shape(c, 2, k, 1 + 2 * n);
  if (!s) return;
  s[0] = n;
  for (simsandbox_u32 i = 0; i < 2 * n; i++) s[1 + i] = xy[i];
}

static inline void simsandbox_disc(const simsandbox_call *c, simsandbox_colour k, double x,
                                   double y, double radius) {
  double *s = simsandbox_shape(c, 3, k, 3);
  if (!s) return;
  s[0] = x;
  s[1] = y;
  s[2] = radius;
}

/* Where a text lies at its x: it starts there, is centred, or ends there.
 * It is centred on its y. */
enum { SIMSANDBOX_START, SIMSANDBOX_CENTRE, SIMSANDBOX_END };

/* Text in UTF-8, `height` points high (13 is usual). */
static inline void simsandbox_text(const simsandbox_call *c, simsandbox_colour k, double x,
                                   double y, double height, int at, const char *text) {
  simsandbox_u32 n = 0;
  double *s;
  while (text[n] && n < 10000) n++;
  if (!(s = simsandbox_shape(c, 4, k, 5 + n))) return;
  s[0] = x;
  s[1] = y;
  s[2] = height;
  s[3] = at;
  s[4] = n;
  for (simsandbox_u32 i = 0; i < n; i++) s[5 + i] = (unsigned char)text[i];
}

/* A number with so many decimals, as text. */
static inline void simsandbox_number(const simsandbox_call *c, simsandbox_colour k, double x,
                                     double y, double height, int at, double value, int decimals) {
  double *s = simsandbox_shape(c, 5, k, 6);
  if (!s) return;
  s[0] = x;
  s[1] = y;
  s[2] = height;
  s[3] = at;
  s[4] = value;
  s[5] = decimals;
}

#ifdef __cplusplus
}
#endif
#endif
