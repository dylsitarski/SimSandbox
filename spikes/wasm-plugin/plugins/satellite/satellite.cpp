// The plugin's side of SGP4 (Vallado's code, unchanged): orbital elements
// in, position and velocity out.
#include "SGP4.h"
extern "C" {
#include "../simsandbox_plugin.h"
SIMSANDBOX_PLUGIN(256)

// p: epoch (days since 1949-12-31), drag term, mean motion (rad/min),
// eccentricity, inclination, node, perigee, mean anomaly (rad).
EXPORT(sgp4_outputs)(double t, const double *p, const double *u, const double *x, double *y) {
  elsetrec s = {};
  double r[3], v[3];
  // Set up again at each call, so nothing is remembered between calls.
  SGP4Funcs::sgp4init(wgs72, 'i', "0", p[0], p[1], 0, 0, p[3], p[6], p[4], p[7], p[2], p[5], s);
  SGP4Funcs::sgp4(s, t / 60.0, r, v);
  for (int i = 0; i < 3; i++) y[i] = s.error ? __builtin_nan("") : r[i];
  for (int i = 0; i < 3; i++) y[3 + i] = s.error ? __builtin_nan("") : v[i];
}
}
