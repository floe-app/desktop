//! Damped springs: the source of every "smooth" motion in Floe.
//!
//! Both the cursor and the camera chase a moving target through a spring.
//! Compared with easing curves, springs keep velocity continuous when the
//! target changes mid-flight, which is exactly what happens when a user
//! changes direction or clicks again while the camera is still travelling.
//!
//! The spring is integrated with its closed-form solution rather than Euler
//! steps, so it is unconditionally stable and gives identical results at any
//! sample rate.

use serde::{Deserialize, Serialize};

/// Physical parameters of a mass on a damped spring.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpringParams {
    /// Spring constant `k`: higher pulls harder towards the target.
    pub stiffness: f32,
    /// Friction `c`: higher removes oscillation and slows the approach.
    pub damping: f32,
    /// Mass `m` of the moving body.
    pub mass: f32,
}

impl SpringParams {
    pub const fn new(stiffness: f32, damping: f32, mass: f32) -> Self {
        SpringParams {
            stiffness,
            damping,
            mass,
        }
    }

    /// Designer-friendly constructor.
    ///
    /// * `response`: roughly how long (seconds) the spring takes to settle.
    /// * `damping_ratio`: `1.0` is critically damped (fastest approach with
    ///   no overshoot), below `1.0` overshoots and bounces, above is sluggish.
    pub fn from_response(response: f32, damping_ratio: f32) -> Self {
        let response = response.max(1e-3);
        let omega = std::f32::consts::TAU / response;
        SpringParams {
            stiffness: omega * omega,
            damping: 2.0 * damping_ratio * omega,
            mass: 1.0,
        }
    }

    /// Undamped angular frequency `ω₀ = √(k/m)`.
    fn omega(&self) -> f32 {
        (self.stiffness / self.mass).max(0.0).sqrt()
    }

    /// Damping ratio `ζ = c / (2√(km))`.
    fn zeta(&self) -> f32 {
        self.damping / (2.0 * (self.stiffness * self.mass).max(1e-12).sqrt())
    }
}

/// A one-dimensional spring state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
}

impl Spring {
    /// A spring resting at `value`.
    pub const fn at(value: f32) -> Self {
        Spring {
            value,
            velocity: 0.0,
        }
    }

    /// Advances the spring by `dt` seconds towards `target`.
    ///
    /// Solves `m·x″ + c·x′ + k·(x − target) = 0` exactly for the three damping
    /// regimes, starting from the current value and velocity.
    pub fn step(&mut self, target: f32, params: &SpringParams, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let omega = params.omega();
        if omega <= f32::EPSILON {
            return;
        }
        let zeta = params.zeta();
        // Work relative to the target so the equilibrium is at zero.
        let x0 = self.value - target;
        let v0 = self.velocity;

        let (x, v) = if (zeta - 1.0).abs() < 1e-4 {
            // Critically damped: x(t) = e^(−ωt) · (x0 + (v0 + ω·x0)·t)
            let c = v0 + omega * x0;
            let decay = (-omega * dt).exp();
            (decay * (x0 + c * dt), decay * (v0 - omega * c * dt))
        } else if zeta < 1.0 {
            // Under-damped: a decaying oscillation at the damped frequency.
            let alpha = zeta * omega;
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-alpha * dt).exp();
            let (sin, cos) = (omega_d * dt).sin_cos();
            let b = (v0 + alpha * x0) / omega_d;
            (
                decay * (x0 * cos + b * sin),
                decay * (v0 * cos - ((alpha * v0 + omega * omega * x0) / omega_d) * sin),
            )
        } else {
            // Over-damped: the sum of two decaying exponentials.
            let root = (zeta * zeta - 1.0).sqrt();
            let r1 = -omega * (zeta - root);
            let r2 = -omega * (zeta + root);
            let c1 = (v0 - r2 * x0) / (r1 - r2);
            let c2 = x0 - c1;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };

        self.value = target + x;
        self.velocity = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(params: SpringParams, dt: f32, seconds: f32) -> (Spring, f32) {
        let mut spring = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..(seconds / dt) as usize {
            spring.step(1.0, &params, dt);
            peak = peak.max(spring.value);
        }
        (spring, peak)
    }

    #[test]
    fn critically_damped_spring_settles_without_overshoot() {
        let (spring, peak) = settle(SpringParams::from_response(0.3, 1.0), 1.0 / 120.0, 2.0);
        assert!((spring.value - 1.0).abs() < 1e-3);
        assert!(peak <= 1.0 + 1e-4, "overshot to {peak}");
    }

    #[test]
    fn under_damped_spring_overshoots_then_settles() {
        let (spring, peak) = settle(SpringParams::from_response(0.3, 0.4), 1.0 / 120.0, 4.0);
        assert!(peak > 1.05, "expected a bounce, peak was {peak}");
        assert!((spring.value - 1.0).abs() < 1e-3);
    }

    #[test]
    fn over_damped_spring_still_arrives() {
        let (spring, peak) = settle(SpringParams::from_response(0.3, 2.5), 1.0 / 120.0, 6.0);
        assert!(peak <= 1.0 + 1e-4);
        assert!((spring.value - 1.0).abs() < 1e-2);
    }

    #[test]
    fn result_does_not_depend_on_the_step_size() {
        // The closed-form solution means 1 big step equals many small ones.
        let params = SpringParams::from_response(0.4, 0.7);
        let mut coarse = Spring::at(0.0);
        coarse.step(1.0, &params, 0.5);
        let mut fine = Spring::at(0.0);
        for _ in 0..500 {
            fine.step(1.0, &params, 0.001);
        }
        assert!((coarse.value - fine.value).abs() < 1e-3);
        assert!((coarse.velocity - fine.velocity).abs() < 1e-2);
    }
}
