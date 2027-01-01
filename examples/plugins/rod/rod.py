"""The block "rod" of plugin.json: conduction, by Crank-Nicolson steps."""

from simsandbox_plugin import run

from math import pi, sin

ALPHA, LENGTH, LEFT, RIGHT, PEAK = range(5)
N = 21


def rod_init(c):
    left, right, peak = c.p[LEFT], c.p[RIGHT], c.p[PEAK]
    for i in range(N):
        s = i / (N - 1)
        c.x[i] = left + (right - left) * s + peak * sin(pi * s)


def rod_step(c):
    """From the temperatures at t to those at t + dt: half the flow as it is
    now and half as it will be, which takes a tridiagonal system."""
    if c.p[LENGTH] <= 0:
        c.fail("length: a rod is longer than nothing")
    r = 0.5 * c.p[ALPHA] * c.dt * ((N - 1) / c.p[LENGTH]) ** 2
    was = list(c.x)
    was[0], was[-1] = c.p[LEFT], c.p[RIGHT]
    # Down: each row less the one above it.
    over, rest = [0.0] * N, [was[0]] * N
    for i in range(1, N - 1):
        right_side = was[i] + r * (was[i - 1] - 2 * was[i] + was[i + 1])
        pivot = 1 + 2 * r - r * over[i - 1]
        over[i] = r / pivot
        rest[i] = (right_side + r * rest[i - 1]) / pivot
    # And up.
    c.x[N - 1] = was[-1]
    for i in range(N - 2, 0, -1):
        c.x[i] = rest[i] + over[i] * c.x[i + 1]
    c.x[0] = was[0]


def rod_outputs(c):
    c.y[:N] = c.x
    c.y[N] = c.x[N // 2]


run()
