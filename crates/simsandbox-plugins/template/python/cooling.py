"""The block "cooling" of plugin.json. README.md says how to test it.

Each list is in the order written there: c.p parameters, c.u inputs,
c.x states, c.y outputs."""

# First, so that what the program prints reaches SimSandbox's messages.
from simsandbox_plugin import run

K, T0 = 0, 1  # parameters


def cooling_init(c):
    """The states at the start."""
    c.x[0] = c.p[T0]


def cooling_rhs(c):
    """How fast each state changes, per second."""
    room, T = c.u[0], c.x[0]
    if c.p[K] < 0:
        c.fail("k is negative: the body would run away from the room")
    c.dx[0] = c.p[K] * (room - T)


def cooling_outputs(c):
    """The outputs, from the states."""
    c.y[0] = c.x[0]


run()
