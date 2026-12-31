/* A block and a view. README.md says how to build and test them. */
#include "simsandbox_plugin.h"

/* The block "cooling" of plugin.json. Each list is in the order written
 * there: c->p parameters, c->u inputs, c->x states, c->y outputs. */
SIMSANDBOX_BLOCK(cooling)

enum { K, T0 }; /* parameters */

/* The states at the start. */
void cooling_init(const call *c) { c->x[0] = c->p[T0]; }

/* How fast each state changes, per second. */
void cooling_rhs(const call *c) {
  double room = c->u[0], T = c->x[0];
  if (c->p[K] < 0) {
    simsandbox_fail(c, "k is negative: the body would run away from the room");
    return;
  }
  c->dx[0] = c->p[K] * (room - T);
}

/* The outputs, from the states. */
void cooling_outputs(const call *c) { c->y[0] = c->x[0]; }

/* The view "thermometer": c->view has the area, in points from its top
 * left corner, and the signals; c->p its style. */
SIMSANDBOX_VIEW(thermometer)

enum { LOW, HIGH };

void thermometer_draw(const call *c) {
  const view *v = c->view;
  const double *T = simsandbox_signal(c, 0, 0); /* slot 0, its first signal */
  const colour glass = {0.5, 0.5, 0.5, 0.3}, red = {0.9, 0.3, 0.25, 1};
  double now = T[v->n - 1]; /* the last sample */
  double full = (now - c->p[LOW]) / (c->p[HIGH] - c->p[LOW]);
  if (!(full > 0)) full = 0;
  if (full > 1) full = 1;
  double x = v->width / 2, top = 0.1 * v->height, bottom = 0.8 * v->height;
  double level = bottom - full * (bottom - top);
  double tube[] = {x - 10, top, x + 10, top, x + 10, bottom, x - 10, bottom};
  double fluid[] = {x - 10, level, x + 10, level, x + 10, bottom, x - 10, bottom};
  simsandbox_fill(c, glass, 4, tube);
  simsandbox_fill(c, red, 4, fluid);
  simsandbox_disc(c, red, x, bottom + 12, 20);
  simsandbox_number(c, v->text, x + 60, level, 16, SIMSANDBOX_END, now - 273.15, 1);
  simsandbox_text(c, v->text, x + 64, level, 16, SIMSANDBOX_START, "\u00b0C");
}
