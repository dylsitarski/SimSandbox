/* A mass on a spring, pushed by an input: the smallest plugin. */
#include "simsandbox_plugin.h"

SIMSANDBOX_BLOCK(spring)

enum { K, C, X0 }; /* parameters, in plugin.json's order */

void spring_init(const call *c) {
  c->x[0] = c->p[X0];
  c->x[1] = 0;
}

void spring_rhs(const call *c) {
  c->dx[0] = c->x[1];
  c->dx[1] = c->u[0] - c->p[K] * c->x[0] - c->p[C] * c->x[1];
}

void spring_outputs(const call *c) { c->y[0] = c->x[0]; }

/* The spring itself, where it is at the last sample. */
SIMSANDBOX_VIEW(coil)

enum { TURNS = 12 };

static double size(double v) { return v < 0 ? -v : v; }

void coil_draw(const call *c) {
  const view *v = c->view;
  const double *x = simsandbox_signal(c, 0, 0);
  const colour metal = {0.55, 0.65, 0.8, 1}, mass = {0.9, 0.45, 0.2, 1};
  double far = 1e-9, now = x[v->n - 1];
  /* The scale fits the whole run, so it stays while the mass moves. */
  for (unsigned k = 0; k < v->n; k++)
    if (size(x[k]) > far) far = size(x[k]);
  double middle = 0.55 * v->width, floor = 0.6 * v->height, wall = 0.05 * v->width;
  double at = middle + 0.3 * v->width * now / far;
  double half = 0.05 * v->width, high = 0.12 * v->height;
  double ground[] = {wall, floor - 2.5 * high, wall, floor, 0.95 * v->width, floor};
  double rest[] = {middle, floor, middle, floor + 8};
  double box[] = {at - half, floor - 2 * high, at + half, floor - 2 * high,
                  at + half, floor,            at - half, floor};
  double coil[2 * (TURNS + 1)];
  for (int k = 0; k <= TURNS; k++) {
    coil[2 * k] = wall + (at - half - wall) * k / TURNS;
    coil[2 * k + 1] = floor - high + (k == 0 || k == TURNS ? 0 : k % 2 ? 0.6 : -0.6) * high;
  }
  simsandbox_line(c, v->text, 1.5, 3, ground);
  simsandbox_line(c, v->text, 1.5, 2, rest);
  simsandbox_text(c, v->text, middle, floor + 18, 12, SIMSANDBOX_CENTRE, "at rest");
  simsandbox_line(c, metal, 2, TURNS + 1, coil);
  simsandbox_fill(c, mass, 4, box);
  simsandbox_number(c, v->text, at, floor - 2 * high - 12, 13, SIMSANDBOX_CENTRE, now, 2);
}
