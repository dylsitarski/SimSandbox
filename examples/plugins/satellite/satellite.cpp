// The plugin's side of SGP4 (Vallado's code, unchanged): orbital elements
// in, position and velocity out.
#include "SGP4.h"
#include "simsandbox_plugin.h"

SIMSANDBOX_BLOCK(sgp4)

static const char *why(int error) {
  switch (error) {
  case 1: return "SGP4: the mean elements leave their range (eccentricity or semi-major axis)";
  case 2: return "SGP4: the mean motion is not positive";
  case 3: return "SGP4: the eccentricity, perturbed, leaves 0 to 1";
  case 4: return "SGP4: the semi-latus rectum is negative";
  case 6: return "SGP4: the satellite has decayed";
  default: return "SGP4: an error it does not name";
  }
}

// p: epoch (days since 1949-12-31), drag term, mean motion (rad/min),
// eccentricity, inclination, node, perigee, mean anomaly (rad).
void sgp4_outputs(const call *c) {
  const double *p = c->p;
  elsetrec s = {};
  double r[3], v[3];
  // Set up again at each call, so nothing is remembered between calls.
  SGP4Funcs::sgp4init(wgs72, 'i', "0", p[0], p[1], 0, 0, p[3], p[6], p[4], p[7], p[2], p[5], s);
  SGP4Funcs::sgp4(s, c->t / 60.0, r, v);
  if (s.error) return simsandbox_fail(c, why(s.error));
  for (int i = 0; i < 3; i++) c->y[i] = r[i];
  for (int i = 0; i < 3; i++) c->y[3 + i] = v[i];
}
