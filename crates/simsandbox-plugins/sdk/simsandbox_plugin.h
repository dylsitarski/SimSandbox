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
 * rewinds x only, unless plugin.json says "memory".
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
 *
 * Code that needs threads, a library of the machine or a graphics card runs
 * as a program instead (ADR 0126). The source stays as it is, with one line
 * more, in one file, which names each block by its kind:
 *
 *   SIMSANDBOX_MAIN(SIMSANDBOX_EQUATIONS(spring))
 *
 * Any compiler builds it, `cc -O2 spring.c -o spring -lm`, and plugin.json
 * names it: "code": {"process": {"program": "./spring", "needs": ...}}.
 * What it prints is shown by the app, and where the program crashes. Built to
 * WebAssembly the line is nothing.
 */
#ifndef SIMSANDBOX_PLUGIN_H
#define SIMSANDBOX_PLUGIN_H

#ifndef __wasm__ /* a program of its own */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#else
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#endif
#endif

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

#ifdef __wasm__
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

#define SIMSANDBOX_MAIN(...)
#else
#define SIMSANDBOX_BLOCK(name)                    \
  void name##_init(const simsandbox_call *c);     \
  void name##_rhs(const simsandbox_call *c);      \
  void name##_step(const simsandbox_call *c);     \
  void name##_outputs(const simsandbox_call *c);  \
  void name##_save(const simsandbox_call *c);     \
  void name##_restore(const simsandbox_call *c);
/* A program has no views: their functions are left as they are. */
#define SIMSANDBOX_VIEW(name) void name##_draw(const simsandbox_call *c);
#endif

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

/* For a program whose block keeps more than its states and says "memory":
 * "saved" ("replayed" needs nothing here). NAME_save gives SimSandbox all
 * that changed since init, piece by piece, and NAME_restore, always called
 * after init, takes the same pieces back in the same order:
 *
 *   void heat_save(const call *c)    { simsandbox_keep(c, field, sizeof field); }
 *   void heat_restore(const call *c) { simsandbox_take(c, field, sizeof field); }
 *
 * A module's memory is saved whole, without them. */
#ifdef __wasm__
static inline void simsandbox_keep(const simsandbox_call *c, const void *from,
                                   simsandbox_u64 bytes) {
  (void)c, (void)from, (void)bytes;
}
static inline void simsandbox_take(const simsandbox_call *c, void *into, simsandbox_u64 bytes) {
  (void)c, (void)into, (void)bytes;
}
#else

/* A call as the program holds it: more behind what the function sees. */
typedef struct simsandbox_held {
  simsandbox_call call; /* first */
  char *bytes;          /* save: what is kept; restore: what is given back */
  simsandbox_u64 n, at, room;
} simsandbox_held;

static inline void simsandbox_keep(const simsandbox_call *c, const void *from,
                                   simsandbox_u64 bytes) {
  simsandbox_held *h = (simsandbox_held *)c;
  if (c->failure || !bytes) return;
  if (bytes > h->room - h->n) {
    simsandbox_u64 room = 2 * h->n + bytes;
    char *more = (char *)realloc(h->bytes, (size_t)room);
    if (!more) {
      simsandbox_fail(c, "no memory left for what it keeps");
      return;
    }
    h->bytes = more;
    h->room = room;
  }
  memcpy(h->bytes + h->n, from, (size_t)bytes);
  h->n += bytes;
}

static inline void simsandbox_take(const simsandbox_call *c, void *into, simsandbox_u64 bytes) {
  simsandbox_held *h = (simsandbox_held *)c;
  if (c->failure || !bytes) return;
  if (bytes > h->n - h->at) {
    simsandbox_fail(c, "it takes back more than it kept");
    return;
  }
  memcpy(into, h->bytes + h->at, (size_t)bytes);
  h->at += bytes;
}

/* A block's functions: init, rhs, step, outputs, save, restore. */
typedef struct simsandbox_entry {
  const char *name;
  void (*f[6])(const simsandbox_call *c);
} simsandbox_entry;

/* A block by its kind, in SIMSANDBOX_MAIN. */
#define SIMSANDBOX_EQUATIONS(name) /* states, no method */ \
  { #name, { name##_init, name##_rhs, 0, name##_outputs, 0, 0 } }
#define SIMSANDBOX_STEPS(name) /* states and a method */ \
  { #name, { name##_init, 0, name##_step, name##_outputs, 0, 0 } }
#define SIMSANDBOX_SAVED(name) /* the same, with "memory": "saved" */ \
  { #name, { name##_init, 0, name##_step, name##_outputs, name##_save, name##_restore } }
#define SIMSANDBOX_FORMULA(name) /* no states */ \
  { #name, { 0, 0, 0, name##_outputs, 0, 0 } }

/* The program's main, once, after the functions: its blocks, with commas
 * between them. */
#define SIMSANDBOX_MAIN(...)                                                    \
  int main(void) {                                                              \
    static const simsandbox_entry blocks[] = {__VA_ARGS__};                     \
    return simsandbox_serve(blocks, (int)(sizeof blocks / sizeof blocks[0]));   \
  }

/* All of n bytes; 0 if the input ends first. */
static inline int simsandbox_read(int from, void *into, simsandbox_u64 n) {
  char *to = (char *)into;
  while (n > 0) {
    unsigned some = n > 0x40000000 ? 0x40000000u : (unsigned)n;
#ifdef _WIN32
    int got = _read(from, to, some);
#else
    int got = (int)read(from, to, some);
    if (got < 0 && errno == EINTR) continue;
#endif
    if (got <= 0) return 0;
    to += got;
    n -= (simsandbox_u64)got;
  }
  return 1;
}

static inline int simsandbox_write(int into, const void *from, simsandbox_u64 n) {
  const char *at = (const char *)from;
  while (n > 0) {
    unsigned some = n > 0x40000000 ? 0x40000000u : (unsigned)n;
#ifdef _WIN32
    int put = _write(into, at, some);
#else
    int put = (int)write(into, at, some);
    if (put < 0 && errno == EINTR) continue;
#endif
    if (put <= 0) return 0;
    at += put;
    n -= (simsandbox_u64)put;
  }
  return 1;
}

/* What follows "key": in the line SimSandbox begins with; 0 if none. */
static inline const char *simsandbox_after(const char *line, const char *key) {
  size_t n = strlen(key);
  for (const char *s = line; (s = strchr(s, '"')) != 0; s++) {
    const char *end = s + 1 + n;
    if (strncmp(s + 1, key, n) != 0 || *end != '"') continue;
    for (end++; *end == ' '; end++) {
    }
    if (*end != ':') continue;
    for (end++; *end == ' '; end++) {
    }
    return end;
  }
  return 0;
}

static inline simsandbox_u32 simsandbox_size(const char *line, const char *key) {
  const char *s = simsandbox_after(line, key);
  return s ? (simsandbox_u32)strtoul(s, 0, 10) : 0;
}

/* Answers SimSandbox's calls until its input ends. */
static inline int simsandbox_serve(const simsandbox_entry *blocks, int n_blocks) {
  static const char *const names[6] = {"init", "rhs", "step", "outputs", "save", "restore"};
  const unsigned short one = 1;
  char line[4096], hello[1024], compiler[200];
  const char *name;
  const simsandbox_entry *b = 0;
  simsandbox_held h;
  simsandbox_call *c = &h.call;
  double *data = 0, *answer;
  simsandbox_u64 data_room = 0, lists, longest;
  size_t n;
  int into, out, nothing;

  if (!getenv("SIMSANDBOX_PACKAGE")) {
    fputs("SimSandbox starts this program: `simsandbox plugin test FOLDER` tries the plugin\n",
          stderr);
    return 1;
  }
  if (*(const unsigned char *)&one != 1 || sizeof(double) != 8) {
    fputs("simsandbox_plugin.h does not know this processor's order of bytes\n", stderr);
    return 1;
  }
  /* The pipes are kept apart: what the code prints goes to the messages,
   * and what it reads is empty. */
#ifdef _WIN32
  into = _dup(0);
  out = _dup(1);
  nothing = _open("NUL", _O_RDONLY);
  _dup2(2, 1);
  _dup2(nothing, 0);
  _close(nothing);
  _setmode(into, _O_BINARY);
  _setmode(out, _O_BINARY);
  setvbuf(stdout, 0, _IONBF, 0);
#else
  into = dup(0);
  out = dup(1);
  nothing = open("/dev/null", O_RDONLY);
  dup2(2, 1);
  dup2(nothing, 0);
  close(nothing);
  setvbuf(stdout, 0, _IOLBF, BUFSIZ);
#endif

  for (n = 0;; n++) {
    if (n == sizeof line) {
      fputs("SimSandbox's first line is too long\n", stderr);
      return 1;
    }
    if (!simsandbox_read(into, line + n, 1)) return 0;
    if (line[n] == '\n') break;
  }
  line[n] = 0;
  name = simsandbox_after(line, "block");
  for (int i = 0; name && i < n_blocks; i++) {
    n = strlen(blocks[i].name);
    if (name[0] == '"' && !strncmp(name + 1, blocks[i].name, n) && name[1 + n] == '"') {
      b = &blocks[i];
    }
  }
  memset(&h, 0, sizeof h);
  c->size = sizeof *c;
  c->n_p = simsandbox_size(line, "p");
  c->n_u = simsandbox_size(line, "u");
  c->n_x = simsandbox_size(line, "x");
  c->n_y = simsandbox_size(line, "y");

  /* What the numbers may depend on, for the run's record. */
#if defined(__VERSION__) && defined(__clang__)
  snprintf(compiler, sizeof compiler, "%s", __VERSION__);
#elif defined(__VERSION__)
  snprintf(compiler, sizeof compiler, "GCC %s", __VERSION__);
#elif defined(_MSC_FULL_VER)
  snprintf(compiler, sizeof compiler, "MSVC %d", _MSC_FULL_VER);
#else
  snprintf(compiler, sizeof compiler, "unknown");
#endif
  for (char *s = compiler; *s; s++) {
    if (*s == '"' || *s == '\\' || (unsigned char)*s < 32) *s = ' ';
  }
  strcpy(hello, "{\"simsandbox\": 1, \"functions\": [");
  for (int i = 0, some = 0; b && i < 6; i++) {
    if (!b->f[i]) continue;
    n = strlen(hello);
    snprintf(hello + n, sizeof hello - n, "%s\"%s\"", some++ ? ", " : "", names[i]);
  }
  n = strlen(hello);
  snprintf(hello + n, sizeof hello - n, "], \"runs\": {\"compiler\": \"%s\"}}\n", compiler);
  if (!simsandbox_write(out, hello, strlen(hello))) return 1;

  lists = (simsandbox_u64)c->n_p + c->n_u + c->n_x;
  /* An answer: its head, 2 numbers long, then x and y at most. */
  longest = 2 + (simsandbox_u64)c->n_x + c->n_y;
  answer = (double *)malloc((size_t)(8 * longest));
  if (!answer) {
    fputs("no memory left for the block's numbers\n", stderr);
    return 1;
  }
  for (;;) {
    struct {
      simsandbox_u32 code, zero;
      simsandbox_u64 size;
    } head;
    double *body = answer + 2;
    const void *given = body;
    void (*f)(const simsandbox_call *);
    if (!simsandbox_read(into, &head, 16)) return 0;
    if (head.size > data_room) {
      free(data);
      data = (double *)malloc((size_t)head.size);
      if (!data) {
        fputs("no memory left for a call\n", stderr);
        return 1;
      }
      data_room = head.size;
    }
    if (!simsandbox_read(into, data, head.size)) return 0;
    f = b && head.code >= 1 && head.code <= 6 ? b->f[head.code - 1] : 0;
    c->failure = 0;
    c->p = c->u = c->x = c->dx = c->y = 0;
    if (!f) {
      simsandbox_fail(c, "the program has no such function");
    } else if (head.code == 5) {
      h.n = 0;
      f(c);
      given = h.bytes;
      head.size = h.n;
    } else if (head.code == 6) {
      char *kept = h.bytes;
      h.bytes = (char *)data;
      h.n = head.size;
      h.at = 0;
      f(c);
      if (h.at < h.n && !c->failure) simsandbox_fail(c, "it takes back less than it kept");
      h.bytes = kept;
      head.size = 0;
    } else if (head.size != 32 + 8 * lists) {
      simsandbox_fail(c, "the call has another size than the block's lists");
    } else {
      memcpy(&c->t, data, 8);
      memcpy(&c->dt, data + 1, 8);
      memcpy(&c->step, data + 2, 8);
      memcpy(&c->stream, data + 3, 8);
      c->p = data + 4;
      c->u = c->p + c->n_p;
      c->x = data + 4 + c->n_p + c->n_u;
      memset(body, 0, (size_t)(8 * (longest - 2)));
      c->dx = head.code == 2 ? body : 0;
      c->y = head.code == 4 ? body : 0;
      f(c);
      head.size = 8 * (simsandbox_u64)(head.code == 4 ? c->n_y : c->n_x);
      if (head.code == 1) {
        given = c->x;
      } else if (head.code == 3 && !c->failure) {
        /* The outputs at the end of the step, along with it. */
        memcpy(body, c->x, (size_t)head.size);
        head.size += 8 * (simsandbox_u64)c->n_y;
        c->t += c->dt;
        c->y = body + c->n_x;
        b->f[3](c);
      }
    }
    head.code = c->failure != 0;
    head.zero = 0;
    if (c->failure) {
      given = c->failure;
      head.size = strlen(c->failure);
      if (head.size > 10000) head.size = 10000;
    }
    /* In one piece if it is short, as each write wakes SimSandbox. */
    memcpy(answer, &head, 16);
    if (given == body) {
      if (!simsandbox_write(out, answer, 16 + head.size)) return 1;
    } else if (!simsandbox_write(out, answer, 16) || !simsandbox_write(out, given, head.size)) {
      return 1;
    }
  }
}
#endif

#ifdef __cplusplus
}
#endif
#endif
