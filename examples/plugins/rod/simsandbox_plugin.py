"""SimSandbox plugins in Python: contract 1 (ADR 0126).

    from simsandbox_plugin import run

    def rod_init(c):
        c.x[:] = c.p[0]

    def rod_step(c):
        c.x[1:-1] += c.dt * c.p[1] * (c.x[2:] - 2 * c.x[1:-1] + c.x[:-2])

    def rod_outputs(c):
        c.y[:] = c.x

    run()

plugin.json says what each number is; the lists are in its order. A block
needs the functions of its kind only:

    states, no method   init, rhs, outputs   solved by SimSandbox
    states, a method    init, step, outputs  steps itself: x at t to x at t + dt
    no states           outputs

Each is given `c`, a Call. Keep nothing between calls in variables of your
own but what never changes: SimSandbox saves and rewinds x only, and may use
the same program for several blocks in turn. What is made once (a mesh, a
solver) belongs before run().

A code that does keep more steps itself, and its entry in plugin.json says
how it is taken back to an earlier time. Each block then has a program of
its own, which init starts afresh:

    "memory": "saved"     it has two more functions: rod_save(), which
                          returns all it keeps, as bytes, and
                          rod_restore(data), which is given them back
    "memory": "replayed"  it cannot: it is started again and given the same
                          calls, which takes as long as the run did

Import this first: from then on, what the program prints goes to
SimSandbox's messages, and is shown where a call fails.

Nothing but Python is needed. With numpy installed the lists are its arrays,
else Python's own (array.array). `simsandbox plugin new FOLDER python` makes
a plugin to start from.
"""

import array
import json
import math
import os
import struct
import sys
import traceback

try:
    import numpy as _np
except ImportError:
    _np = None

__all__ = ["Call", "run"]

_EXCHANGE = 1
_NAMES = {1: "init", 2: "rhs", 3: "step", 4: "outputs", 5: "save", 6: "restore"}
_MASK = (1 << 64) - 1


class Failure(Exception):
    """Raised by Call.fail."""


def _mix(z):
    z = (z + 0x9E3779B97F4A7C15) & _MASK
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & _MASK
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & _MASK
    return z ^ (z >> 31)


class Call:
    """What a function is given."""

    __slots__ = ("t", "dt", "step", "stream", "p", "u", "x", "dx", "y")

    t: float  #: the time, in seconds
    dt: float  #: step: how far to go
    step: int  #: step: steps taken before this one
    stream: int  #: step: the block's random stream
    p: "object"  #: parameters
    u: "object"  #: inputs; NaN in init, where they are not known yet
    x: "object"  #: states: written by init and step, else read
    dx: "object"  #: rhs: write their rates here
    y: "object"  #: outputs: write them here

    def fail(self, reason):
        """The step fails, giving this reason. Does not return."""
        raise Failure(reason)

    # Random numbers for step: the same for the same block, step, id (which
    # agent, cell or sample) and purpose (which draw), so that a run,
    # rewound, draws them again. They are SimSandbox's own.

    def bits(self, id, purpose):
        """64 random bits."""
        at = _mix(_mix(self.stream ^ _mix(self.step)) ^ _mix((id & _MASK) ^ 0x5851F42D4C957F2D))
        return _mix(at ^ _mix((purpose + 0x2545F4914F6CDD1D) & _MASK))

    def unit(self, id, purpose):
        """Uniform from 0 to 1, 1 excluded."""
        return (self.bits(id, purpose) >> 11) / 9007199254740992.0

    def below(self, id, purpose, n):
        """A whole number from 0 to n, n excluded (0 if n is 0)."""
        return (self.bits(id, purpose) * n) >> 64

    def normal(self, id, purpose):
        """From the standard normal distribution, by the draws 2 * purpose
        and 2 * purpose + 1."""
        u = 1.0 - self.unit(id, 2 * purpose)
        v = self.unit(id, 2 * purpose + 1)
        return math.sqrt(-2.0 * math.log(u)) * math.cos(math.tau * v)


def _own_pipes():
    """SimSandbox's ends of the program's input and output, which print()
    and what a library prints then no longer reach."""
    sys.stdout.flush()
    into, out = os.dup(0), os.dup(1)
    os.dup2(2, 1)
    nothing = os.open(os.devnull, os.O_RDONLY)
    os.dup2(nothing, 0)
    os.close(nothing)
    if os.name == "nt":
        import msvcrt

        msvcrt.setmode(into, os.O_BINARY)
        msvcrt.setmode(out, os.O_BINARY)
    # Lines show as they are printed.
    sys.stdout.reconfigure(line_buffering=True)
    return os.fdopen(into, "rb"), os.fdopen(out, "wb")


# Only as SimSandbox starts it: run by hand, or imported by a test, the
# program keeps its own.
_pipes = _own_pipes() if "SIMSANDBOX_PACKAGE" in os.environ else None


def _numbers(data, at, n):
    """n numbers of data, a bytearray, to read and write."""
    if _np is not None:
        return _np.frombuffer(data, "<f8", n, at)
    a = array.array("d")
    a.frombytes(bytes(data[at : at + 8 * n]))
    if sys.byteorder == "big":
        a.byteswap()
    return a


def _zeros(n):
    return _np.zeros(n) if _np is not None else array.array("d", bytes(8 * n))


def _bytes(name, values, n):
    if len(values) != n:
        raise Failure(f"its {name} has {len(values)} numbers, not {n}: write into c.{name}[...]")
    if _np is not None:
        return _np.asarray(values, "<f8").tobytes()
    a = array.array("d", values)
    if sys.byteorder == "big":
        a.byteswap()
    return a.tobytes()


def _saved(block, data):
    try:
        return memoryview(data).tobytes()
    except TypeError:
        kind = type(data).__name__
        raise Failure(
            f"{block}_save returned {kind}, not bytes: pickle.dumps(...) makes them of anything"
        ) from None


def _versions():
    """What the numbers may depend on, for the run's record."""
    runs = {"python": sys.version.split()[0]}
    for name, module in list(sys.modules.items()):
        version = getattr(module, "__version__", None)
        known = name.startswith("_") or name in getattr(sys, "stdlib_module_names", ())
        if "." not in name and not known and isinstance(version, str):
            runs[name] = version
    return runs


def run(functions=None):
    """Answer SimSandbox's calls until it is done. `functions` are the
    blocks' functions by name; if not given, those of the program."""
    if _pipes is None:
        raise SystemExit(
            "SimSandbox starts this program: `simsandbox plugin test FOLDER` tries the plugin"
        )
    if functions is None:
        functions = vars(sys.modules["__main__"])
    into, out = _pipes
    first = into.readline()
    if not first:
        return
    asked = json.loads(first)
    block, sizes = asked["block"], asked["sizes"]
    n_p, n_u, n_x, n_y = (sizes[k] for k in "puxy")
    have = {}
    for code, name in _NAMES.items():
        f = functions.get(f"{block}_{name}")
        if callable(f):
            have[code] = f
    hello = {
        "simsandbox": _EXCHANGE,
        "functions": [_NAMES[c] for c in have],
        "runs": _versions(),
    }
    out.write(json.dumps(hello).encode() + b"\n")
    out.flush()

    head, start = struct.Struct("<IIQ"), struct.Struct("<ddQQ")
    c = Call()

    def called(code, data):
        c.t, c.dt, c.step, c.stream = start.unpack_from(data)
        at = start.size
        c.p = _numbers(data, at, n_p)
        c.u = _numbers(data, at + 8 * n_p, n_u)
        c.x = _numbers(data, at + 8 * (n_p + n_u), n_x)
        c.dx = _zeros(n_x if code == 2 else 0)
        c.y = _zeros(n_y if code >= 3 else 0)
        have[code](c)
        if code == 1:
            return _bytes("x", c.x, n_x)
        if code == 2:
            return _bytes("dx", c.dx, n_x)
        if code == 4:
            return _bytes("y", c.y, n_y)
        # The outputs at the end of the step, along with it.
        answer = _bytes("x", c.x, n_x)
        c.t += c.dt
        c.y = _zeros(n_y)
        have[4](c)
        return answer + _bytes("y", c.y, n_y)

    while True:
        data = into.read(head.size)
        if len(data) < head.size:
            return
        code, _, size = head.unpack(data)
        data = bytearray(into.read(size))
        if len(data) < size:
            return
        try:
            if code == 5:
                answer, status = _saved(block, have[5]()), 0
            elif code == 6:
                have[6](bytes(data))
                answer, status = b"", 0
            else:
                answer, status = called(code, data), 0
        except Failure as e:
            status, answer = 1, str(e).encode()[:10000]
        except Exception as e:
            traceback.print_exc()
            where = traceback.extract_tb(e.__traceback__)[-1]
            place = f"{os.path.basename(where.filename)} line {where.lineno}"
            status = 1
            answer = f"{type(e).__name__}: {e} ({place})".encode(errors="replace")[:10000]
        out.write(head.pack(status, 0, len(answer)) + answer)
        out.flush()
