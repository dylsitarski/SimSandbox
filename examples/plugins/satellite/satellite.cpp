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

// The Earth and the satellite's path around it, seen from outside; what
// lies behind the Earth is drawn faintly. Slots: x, y, z in km.
SIMSANDBOX_VIEW(orbit)

namespace {
const double EARTH = 6378.135;
const double PI = 3.141592653589793;

struct Globe {
  const call *c;
  const view *v;
  double scale;
  // A point of space on screen, and how near it is.
  double place(const double *p, double *xy) const {
    double right = 0, up = 0, near = 0;
    for (int i = 0; i < 3; i++) {
      right += v->right[i] * p[i];
      up += v->up[i] * p[i];
      near += v->toward[i] * p[i];
    }
    xy[0] = v->width / 2 + scale * right;
    xy[1] = v->height / 2 - scale * up;
    return near;
  }
  bool hidden(const double *xy, double near) const {
    double a = xy[0] - v->width / 2, b = xy[1] - v->height / 2;
    return near < 0 && a * a + b * b < EARTH * EARTH * scale * scale;
  }
};

// A line in pieces, each of one colour: seen or hidden.
struct Path {
  const Globe &g;
  colour seen, hidden;
  double width;
  double xy[2 * 128];
  unsigned n = 0;
  bool behind = false;
  void flush() {
    if (n > 1) simsandbox_line(g.c, behind ? hidden : seen, width, n, xy);
  }
  void to(const double *p) {
    double at[2];
    bool b = g.hidden(at, g.place(p, at));
    if (n == 128 || (n && b != behind)) {
      flush();
      xy[0] = xy[2 * n - 2];
      xy[1] = xy[2 * n - 1];
      n = 1;
    }
    behind = b;
    xy[2 * n] = at[0];
    xy[2 * n + 1] = at[1];
    n++;
  }
};
} // namespace

void orbit_draw(const call *c) {
  const view *v = c->view;
  const double *r[3];
  for (int i = 0; i < 3; i++) r[i] = simsandbox_signal(c, i, 0);
  double far = EARTH;
  for (unsigned k = 0; k < v->n; k++) {
    double d = sqrt(r[0][k] * r[0][k] + r[1][k] * r[1][k] + r[2][k] * r[2][k]);
    if (d > far) far = d;
  }
  double side = v->width < v->height ? v->width : v->height;
  Globe g = {c, v, 0.45 * side / far * v->zoom};
  const colour sea = {0.16, 0.36, 0.62, 1}, grid = {1, 1, 1, 0.25}, none = {0, 0, 0, 0};
  const colour path = {0.95, 0.55, 0.15, 1}, faint = {0.95, 0.55, 0.15, 0.25};
  simsandbox_disc(c, sea, v->width / 2, v->height / 2, EARTH * g.scale);
  // Meridians and parallels every 30 degrees.
  const double step = PI / 36;
  for (int line = 0; line < 11; line++) {
    Path l = {g, grid, none, 1};
    for (int k = 0; k <= 72; k++) {
      double lat = line < 6 ? k * step : (line - 8) * PI / 6;
      double lon = line < 6 ? line * PI / 6 : k * step;
      double p[] = {EARTH * cos(lat) * cos(lon), EARTH * cos(lat) * sin(lon), EARTH * sin(lat)};
      l.to(p);
    }
    l.flush();
  }
  Path way = {g, path, faint, 2};
  double p[3] = {}, xy[2];
  for (unsigned k = 0; k < v->n; k++) {
    for (int i = 0; i < 3; i++) p[i] = r[i][k];
    way.to(p);
  }
  way.flush();
  const colour red = {1, 0.3, 0.25, 1}, dim = {1, 0.3, 0.25, 0.35};
  simsandbox_disc(c, g.hidden(xy, g.place(p, xy)) ? dim : red, xy[0], xy[1], 5);
}
