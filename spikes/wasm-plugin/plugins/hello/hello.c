/* A mass on a spring, pushed by an input: the smallest plugin. */
#include "../simsandbox_plugin.h"
SIMSANDBOX_PLUGIN(64)

EXPORT(spring_init)(const double *p, double *x) { x[0] = p[2]; x[1] = 0; }

EXPORT(spring_rhs)(double t, const double *p, const double *u, const double *x, double *dx) {
  dx[0] = x[1];
  dx[1] = u[0] - p[0] * x[0] - p[1] * x[1];
}

EXPORT(spring_outputs)(double t, const double *p, const double *u, const double *x, double *y) {
  y[0] = x[0];
}
