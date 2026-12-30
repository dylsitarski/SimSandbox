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
