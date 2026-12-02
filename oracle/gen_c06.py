"""Reference data of work package C06 -> fixtures/c06/.

Failure paths and boundary cases of ``pooltool/physics/resolve/stronge_compliant.py`` that the
ordinary tables ``fixtures/unit/resolve/stronge__*.json`` (physically consistent arguments) do
not reach: division by zero in numba and in plain Python, ``assert`` chains, ``math.sin`` of an
infinite value in plain Python, the ``np.isclose`` shortcuts of the two slip times, the
``toms748`` errors, and the f-string of the closing ``logger.debug`` of
``resolve_collinear_compliant_frictional_inelastic_collision``.

    .\\oracle\\run.ps1 oracle\\gen_c06.py                 -> fixtures/c06/
    .\\oracle\\run.ps1 oracle\\gen_c06.py --out some\\dir  -> some\\dir/c06/

The module also exposes ``generate(out)`` like every generator of ``gen_all.py``.

``c06/edge_cases.json`` is one case table; a case is ``{"in": {"fn": <function name>, "args":
{<keyword arguments>}}, "out": ... | "error": ...}``. Arguments that a Python default supplies
are left out of ``args``. Non-finite floats are the strings ``"NaN"``, ``"Infinity"``,
``"-Infinity"``.
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path

import common as c  # noqa: F401  (isolation check first)

import pooltool.physics.resolve.stronge_compliant as sc

SUB = "c06"
INF = float("inf")
NAN = float("nan")

# The default Stronge cushion constants (ball mass of the default BallParams, k_n and the
# mass-matrix coefficients of ball_cushion/stronge_compliant/model.py).
M = 0.170097
BETA_T = 3.5
BETA_N = 1.0
K_N = 1e3
OMEGA_N = math.sqrt(BETA_N * K_N / M)
T_C = math.pi / (2 * OMEGA_N)


def resolve_case(v_t_0, v_n_0, mu, e_n, eta_squared, m=M, beta_t=BETA_T, beta_n=BETA_N, k_n=K_N):
    return {
        "v_t_0": v_t_0,
        "v_n_0": v_n_0,
        "m": m,
        "beta_t": beta_t,
        "beta_n": beta_n,
        "mu": mu,
        "e_n": e_n,
        "k_n": k_n,
        "eta_squared": eta_squared,
    }


def cases() -> list[dict]:
    out: list[dict] = []

    def add(fn: str, **args) -> None:
        out.append({"fn": fn, "args": args})

    # ---- division by zero and non-finite values in the one-line formulas
    for e_n in (0.0, -0.0, 1e-300, 5e-324, INF, -INF, NAN, -1.0, 1.0):
        add("t_c_shift", e_n=e_n)
        add("phase_angle_restitution", time=0.01, omega_n=OMEGA_N, e_n=e_n)
        add("nd_S", tau=2.0, e_n=e_n)
        add("nd_C", tau=2.0, e_n=e_n)
        add("C", time=0.03, t_c=T_C, omega_n=OMEGA_N, e_n=e_n)
        add("v_n_restitution", time=0.03, v_n_0=-1.0, omega_n=OMEGA_N, e_n=e_n)
        add("u_t_dot_initial_slip_restitution", time=0.03, v_n_0=-1.0, mu=0.3,
            eta_squared=1.5, omega_n=OMEGA_N, e_n=e_n)
        add("is_gross_slip", v_t_0_by_v_n_0=0.1, mu=0.3, e_n=e_n, eta_squared=1.5,
            beta_t_by_beta_n=3.5)
    for tau in (INF, -INF, NAN, 1.0, 0.0):
        add("nd_S", tau=tau, e_n=0.7)
        add("nd_C", tau=tau, e_n=0.7)
    for nu in (1.0, 2.0, 0.0, 0.5, -1.0, 3.0, NAN, INF):
        add("normal_tangent_stiffness_ratio", poisson_ratio=nu)
        add("omega_ratio_from_poisson_ratio", poisson_ratio=nu, beta_t=3.5, beta_n=1.0)
    add("omega_ratio_from_poisson_ratio", poisson_ratio=0.3, beta_t=3.5, beta_n=0.0)
    add("omega_ratio_from_poisson_ratio", poisson_ratio=0.3, beta_t=-3.5, beta_n=1.0)
    for omega_ratio in (0.0, 1.0, 1.7, 2.0, math.sqrt(7.0), INF, NAN, 1e200):
        add("poisson_ratio_from_omega_ratio", omega_ratio=omega_ratio, beta_t=3.5, beta_n=1.0)
    add("poisson_ratio_from_omega_ratio", omega_ratio=1.7, beta_t=3.5, beta_n=0.0)
    for omega_n in (0.0, -0.0, -1.0, INF, NAN):
        add("compression_duration", omega_n=omega_n)
    for m in (0.0, -1.0, INF, NAN, M):
        add("frequency_n", beta_n=1.0, k_n=1e3, m=m)
    add("frequency_n", beta_n=-1.0, k_n=1e3, m=M)
    for eta in (0.0, -1.5, INF, NAN, 1.5):
        add("frequency_t", omega_n=OMEGA_N, beta_t_by_beta_n=3.5, eta_squared=eta)
    add("collision_duration", t_c=T_C, e_n=NAN)

    # ---- asserts of the force functions (order, NaN)
    base = dict(v_n_0=-1.0, beta_n=1.0, omega_n=OMEGA_N)
    for time in (-1.0, -0.0, 0.0, NAN, INF):
        add("f_per_m_n_compression", time=time, **base)
        add("f_per_m_n_restitution", time=time, e_n=0.7, **base)
    for v_n_0 in (0.0, 1.0, NAN, -0.0):
        add("f_per_m_n_compression", time=0.01, v_n_0=v_n_0, beta_n=1.0, omega_n=OMEGA_N)
    for beta_n in (0.0, -1.0, NAN):
        add("f_per_m_n_compression", time=0.01, v_n_0=-1.0, beta_n=beta_n, omega_n=OMEGA_N)
        add("p_per_m_n_compression", time=0.01, v_n_0=-1.0, beta_n=beta_n, omega_n=OMEGA_N)
        add("p_per_m_n_restitution", time=0.01, v_n_0=-1.0, beta_n=beta_n, omega_n=OMEGA_N,
            e_n=0.7)
    for omega_n in (0.0, -1.0, NAN):
        add("f_per_m_n_compression", time=0.01, v_n_0=-1.0, beta_n=1.0, omega_n=omega_n)
        add("u_t_initial_slip_compression", time=0.01, v_n_0=-1.0, mu=0.3, eta_squared=1.5,
            omega_n=omega_n)
        add("u_t_initial_slip_restitution", time=0.01, v_n_0=-1.0, mu=0.3, eta_squared=1.5,
            omega_n=omega_n, e_n=0.7)
    for e_n in (0.0, -0.5, NAN):
        add("f_per_m_n_restitution", time=0.01, e_n=e_n, **base)
        add("f_per_m_n", time=0.03, compression_duration=T_C, v_n_0=-1.0, beta_n=1.0,
            omega_n=OMEGA_N, e_n=e_n)
    # the switch at the end of the compression phase: time == compression_duration
    for dt in (-1e-9, 0.0, 1e-9):
        add("f_per_m_n", time=T_C + dt, compression_duration=T_C, v_n_0=-1.0, beta_n=1.0,
            omega_n=OMEGA_N, e_n=0.7)
        add("v_n", time=T_C + dt, compression_duration=T_C, v_n_0=-1.0, omega_n=OMEGA_N, e_n=0.7)
        add("p_per_m_n", time=T_C + dt, t_c=T_C, v_n_0=-1.0, beta_n=1.0, omega_n=OMEGA_N, e_n=0.7)
        add("u_t_initial_slip", time=T_C + dt, t_c=T_C, v_n_0=-1.0, mu=0.3, eta_squared=1.5,
            omega_n=OMEGA_N, e_n=0.7)
        add("v_t_initial_slip", time=T_C + dt, t_c=T_C, v_t_0=-0.2, v_n_0=-1.0, mu=0.3,
            beta_t_by_beta_n=3.5, omega_n=OMEGA_N, e_n=0.7)

    # ---- stick functions (defaults, zero divisors)
    add("u_t_stick", time=0.01, omega_t=100.0, v_t_stick_0=-1.0)
    add("v_t_stick", time=0.01, omega_t=100.0, v_t_stick_0=-1.0)
    add("u_t_stick", time=0.01, omega_t=100.0, v_t_stick_0=-1.0, u_t_stick_0=0.002)
    add("v_t_stick", time=0.01, omega_t=100.0, v_t_stick_0=-1.0, u_t_stick_0=0.002)
    add("u_t_stick", time=0.01, omega_t=100.0, v_t_stick_0=-1.0, time_stick=0.004)
    add("v_t_stick", time=0.01, omega_t=100.0, v_t_stick_0=-1.0, time_stick=0.004)
    add("u_t_stick", time=0.01, omega_t=0.0, v_t_stick_0=-1.0)
    add("v_t_stick", time=0.01, omega_t=0.0, v_t_stick_0=-1.0)
    add("u_t_stick", time=0.01, omega_t=INF, v_t_stick_0=-1.0)
    add("v_t_stick", time=0.01, omega_t=INF, v_t_stick_0=-1.0)
    for beta_t in (0.0, 3.5):
        add("f_per_m_t_stick", time=0.012, beta_t=beta_t, omega_t=100.0, v_t_stick=-1.0,
            u_t_stick=0.001, time_stick=0.01)
    for time in (0.005, 0.01, 0.012, 0.015, 0.02, NAN):
        add("f_per_m_t_intermediate_angle_of_incidence", time=time, compression_duration=T_C,
            v_n_0=-1.0, beta_t=3.5, beta_n=1.0, omega_t=100.0, omega_n=OMEGA_N, mu=0.3, e_n=0.5,
            v_t_stick=-1.0, u_t_stick=0.001, time_stick=0.01, time_slip=0.015)
    add("f_per_m_t_slip", time=0.01, compression_duration=T_C, v_n_0=-1.0, beta_n=1.0,
        omega_n=OMEGA_N, mu=0.3, e_n=0.5, s=0.0)

    # ---- is_initial_stick, is_gross_slip at their boundaries
    eta = 1.5
    mu = 0.3
    upper = mu * ((1 + 0.5) * 3.5 - eta / 0.5)
    for r in (mu * eta, math.nextafter(mu * eta, 0.0), math.nextafter(mu * eta, 1.0), upper,
              math.nextafter(upper, 0.0), math.nextafter(upper, 1.0), NAN, INF, -INF):
        add("is_initial_stick", v_t_0_by_v_n_0=r, mu=mu, eta_squared=eta)
        add("is_gross_slip", v_t_0_by_v_n_0=r, mu=mu, e_n=0.5, eta_squared=eta,
            beta_t_by_beta_n=3.5)

    # ---- nondimensional_stick_time_for_initial_slip: chained asserts, acos domain
    for e_n in (0.0, 0.5, 1.0):
        for r in (0.0, 0.2, 0.45, 0.5, 1.05, 1.5, 3.0, 10.0, NAN):
            add("nondimensional_stick_time_for_initial_slip", v_t_0_by_v_n_0=r,
                beta_t_by_beta_n=3.5, mu=0.3, e_n=e_n, eta_squared=1.5)
    for mu_ in (0.0, 0.3):
        add("nondimensional_stick_time_for_initial_slip", v_t_0_by_v_n_0=0.0,
            beta_t_by_beta_n=3.5, mu=mu_, e_n=0.5, eta_squared=1.5)
    add("nondimensional_stick_time_for_initial_slip", v_t_0_by_v_n_0=1.0, beta_t_by_beta_n=3.5,
        mu=0.3, e_n=0.5, eta_squared=3.5)  # eta_squared == beta_t_by_beta_n
    add("stick_time_for_initial_slip", v_t_0_by_v_n_0=0.8, beta_t_by_beta_n=3.5, mu=0.3, e_n=0.5,
        eta_squared=1.5, t_c=T_C)

    # ---- slip_time_for_initial_stick: np.isclose shortcuts, toms748 errors
    def sifs(v, mu=0.3, e_n=0.5, eta=1.4, omega_t=100.0, omega_n=80.0, t_c=0.02, t_f=0.03):
        add("slip_time_for_initial_stick", v_t_0_by_v_n_0=v, omega_t=omega_t, omega_n=omega_n,
            mu=mu, e_n=e_n, eta_squared=eta, t_c=t_c, t_f=t_f)

    sifs(0.0)
    sifs(5e-9)
    sifs(2e-8)
    sifs(-5e-9)
    sifs(0.3 * 1.4)
    sifs(0.3 * 1.4 * (1 + 5e-6))
    sifs(0.3 * 1.4 * (1 + 2e-5))
    sifs(0.2)  # same sign at both ends?
    sifs(0.1, t_f=0.02001)
    sifs(0.1, omega_n=0.0)
    sifs(0.1, e_n=0.0)
    sifs(0.1, omega_t=INF)
    sifs(0.1, omega_t=NAN)
    sifs(0.1, t_c=0.03, t_f=0.03)  # a == b: ValueError
    sifs(0.1, t_c=0.03, t_f=0.02)
    sifs(NAN)
    sifs(0.1, t_c=0.02, t_f=INF)
    sifs(0.1, mu=0.0)
    # a physically consistent initial-stick case with the real constants
    t_f = (1 + 0.6) * T_C
    for r in (0.01, 0.05, 0.1, 0.2, 0.3):
        sifs(r, mu=0.5, e_n=0.6, eta=1.2, omega_t=OMEGA_N * math.sqrt(3.5 / 1.2),
             omega_n=OMEGA_N, t_c=T_C, t_f=t_f)

    # ---- slip_time_for_stick
    def sfs(v_t_0, v_n_0=-1.0, mu=0.3, e_n=0.5, eta=1.5, omega_t=100.0, omega_n=80.0,
            t_c=0.02, t_f=0.03, **stick):
        add("slip_time_for_stick", v_t_0=v_t_0, v_n_0=v_n_0, beta_t_by_beta_n=3.5,
            omega_t=omega_t, omega_n=omega_n, mu=mu, e_n=e_n, eta_squared=eta, t_c=t_c, t_f=t_f,
            **stick)

    sfs(-0.45)  # == mu*eta^2 -> t_c
    sfs(-0.45 * (1 + 5e-6))
    sfs(-0.45 * (1 + 2e-5))
    sfs(-0.3 * ((1 + 0.5) * 3.5 - 1.5 / 0.5))  # == upper boundary -> t_f
    sfs(-1.0, v_n_0=0.0)
    sfs(-1.0, mu=0.0)
    sfs(-1.0, e_n=0.0)
    sfs(-1.0, omega_t=0.0, v_t_stick=-1.0)
    sfs(-1.0, omega_t=0.0)
    sfs(-1.0, omega_n=0.0)
    sfs(-1.0, t_stick=0.025, u_t_stick=0.001, v_t_stick=-1.0)
    sfs(-1.0, t_stick=0.0, u_t_stick=0.001, v_t_stick=-1.0)
    sfs(-1.0, t_stick=0.02, u_t_stick=0.004, v_t_stick=-0.5)
    sfs(-1.0, t_stick=0.019, u_t_stick=0.001, v_t_stick=-1.5)
    sfs(-1.0, t_stick=0.031, u_t_stick=0.001, v_t_stick=-1.0)
    sfs(-1.0, omega_t=INF, t_stick=0.01, u_t_stick=0.001, v_t_stick=-1.0)
    sfs(NAN)

    # ---- the collision itself
    eta_ok = 1.5  # omega_t / omega_n = sqrt(3.5 / 1.5) in (1, 2)
    cases_resolve = [
        resolve_case(-0.3, -0.9, 0.0, 0.8, eta_ok),  # mu = 0: debug f-string divides by zero
        resolve_case(0.0, -0.9, 0.0, 0.8, eta_ok),
        resolve_case(-0.3, -0.9, -0.0, 0.8, eta_ok),
        resolve_case(0.0, -0.9, 0.3, 0.8, eta_ok),  # v_t_0 = 0: initial stick, isclose(0)
        resolve_case(-0.0, -0.9, 0.3, 0.8, eta_ok),
        resolve_case(1e-9, -0.9, 0.3, 0.8, eta_ok),  # assert v_t_0 <= 0
        resolve_case(-0.1, 0.0, 0.3, 0.8, eta_ok),  # assert v_n_0 < 0
        resolve_case(-0.1, 1.0, 0.3, 0.8, eta_ok),
        resolve_case(NAN, -0.9, 0.3, 0.8, eta_ok),
        resolve_case(-0.1, NAN, 0.3, 0.8, eta_ok),
        resolve_case(-0.1, -0.9, NAN, 0.8, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, NAN, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, 0.8, NAN),
        resolve_case(-0.1, -INF, 0.3, 0.8, eta_ok),
        resolve_case(-INF, -0.9, 0.3, 0.8, eta_ok),
        resolve_case(-0.1, -0.9, INF, 0.8, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, INF, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, 0.8, 0.5),  # omega_t/omega_n > 2
        resolve_case(-0.1, -0.9, 0.3, 0.8, 3.5),  # == 1
        resolve_case(-0.1, -0.9, 0.3, 0.8, 4.0),  # < 1
        resolve_case(-0.1, -0.9, 0.3, 0.8, 0.0),  # eta_squared == 0
        resolve_case(-0.1, -0.9, 0.3, 0.8, eta_ok, m=0.0),
        resolve_case(-0.1, -0.9, 0.3, 0.8, eta_ok, m=-1.0),
        resolve_case(-0.1, -0.9, 0.3, 0.8, eta_ok, k_n=0.0),
        resolve_case(-0.1, -0.9, 0.3, 0.8, eta_ok, k_n=-1e3),
        resolve_case(-0.1, -0.9, 0.3, 0.8, eta_ok, beta_n=0.0),
        resolve_case(-0.1, -0.9, 0.3, 0.8, eta_ok, beta_t=0.0),
        resolve_case(-0.1, -0.9, 0.3, 0.0, eta_ok),  # e_n = 0
        resolve_case(-0.1, -0.9, 0.3, -0.5, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, 1.0, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, 1.5, eta_ok),
        resolve_case(-0.1, -0.9, 0.3, 1e-6, eta_ok),
        resolve_case(-5.0, -0.9, 0.3, 0.8, eta_ok),  # gross slip
        resolve_case(-1e-300, -0.9, 0.3, 0.8, eta_ok),
        resolve_case(-0.1, -1e-300, 0.3, 0.8, eta_ok),
        resolve_case(-0.1, -1e-200, 0.3, 0.8, eta_ok),  # mu * v_n_0 underflow path
        resolve_case(-0.1, -1e-310, 0.3, 0.8, eta_ok),
        resolve_case(-0.1, -1e-320, 1e-10, 0.8, eta_ok),
    ]
    # boundaries between the three regimes, for several e_n and eta_squared
    for e_n in (0.2, 0.6, 0.95):
        for eta_sq in (1.0, 1.5, 2.5):
            for mu_ in (0.05, 0.3, 0.9):
                lo = mu_ * eta_sq
                hi = mu_ * ((1 + e_n) * 3.5 - eta_sq / e_n)
                mid = mu_ * 3.5
                for r in (lo, math.nextafter(lo, 0.0), math.nextafter(lo, 9.0),
                          lo * (1 + 5e-6), lo * (1 - 5e-6), mid, math.nextafter(mid, 0.0),
                          math.nextafter(mid, 9.0), hi, math.nextafter(hi, 0.0),
                          math.nextafter(hi, 99.0), hi * (1 - 5e-6), hi * (1 + 5e-6),
                          0.5 * (lo + hi)):
                    if not math.isfinite(r) or r < 0:
                        continue
                    cases_resolve.append(resolve_case(-r, -1.0, mu_, e_n, eta_sq))
    for c_ in cases_resolve:
        add("resolve_collinear_compliant_frictional_inelastic_collision", **c_)
    return out


def call(inp: dict):
    return getattr(sc, inp["fn"])(**inp["args"])


def generate(out: Path) -> None:
    c.case_table(
        out,
        SUB,
        "edge_cases",
        "pooltool.physics.resolve.stronge_compliant (by name, see in.fn)",
        cases(),
        call,
        note=(
            "failure paths and boundary cases of stronge_compliant.py; "
            "in.fn is the function, in.args its keyword arguments (Python defaults left out)"
        ),
    )


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=c.FIXTURES_DIR)
    args = ap.parse_args()
    generate(args.out)


if __name__ == "__main__":
    main()
