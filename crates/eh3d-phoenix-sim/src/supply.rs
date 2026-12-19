// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/supply.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The skeleton of the power-supply assistant (PPCB-023): a specification, a table of topologies
//! with the criterion that each one needs, and two worked designs with ideal parts: a buck
//! converter in continuous conduction and an isolated flyback converter fed from the mains (AC-DC).
//!
//! Every quantity of a report says what kind of result it is ([`ResultKind`]: calculated from the
//! specification by a closed formula, estimated, or assumed) and whether the model that gave it
//! is inside the range of validity that the model declares ([`Validity`]). There is no limit of
//! power: the models declare their ranges, and outside a range the quantity is still given, with
//! the reason. Nothing here has a default: the specification is entered whole, and the ranges of
//! the buck model are the ones of [`BuckRanges`], written down so that they can be read and
//! changed by whoever calls (they are modelling assumptions, not figures of a maker, and are not
//! verified).
//!
//! The flyback is sized at the lowest input and the largest load, in continuous conduction or at
//! its boundary: a bulk capacitor after an ideal bridge (its lowest voltage from the energy that
//! it gives in half a period of the line, with the charging time left out), the reflected voltage
//! from the largest duty cycle, the turns ratio, the inductance of the primary and the voltages
//! and currents of the switch, the windings, the diode and the output capacitor. The efficiency is
//! entered and taken for granted. The leakage inductance and its clamp, the core, the gap, the
//! control loop, the input filter and the safety of the isolation are not in the model.
//!
//! The formulas are the ones of the ideal buck converter in continuous conduction, as in the
//! textbooks of power electronics: the duty cycle is `Vout / Vin`, the peak to peak ripple of the
//! current of the inductor is `Vout (1 - D) / (L fsw)`, the ripple of the voltage across an ideal
//! output capacitor is `ripple / (8 C fsw)` and the current of the input capacitor is
//! `Iout sqrt(D (1 - D))` (the effective value). Losses, the resistance of the series parts, the
//! ripple that the series resistance of a capacitor adds and the saturation of the inductor are
//! not in the model, and each quantity that leaves one of them out says so as `Assumed`. The
//! assistant has been compared with no real supply: the plan needs two supplies built and
//! measured before it is anything more than a prototype.

/// The specification of a supply, entered whole (nothing has a default).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupplySpec {
    /// The lowest input voltage, in volts.
    pub vin_min: f64,
    /// The highest input voltage, in volts.
    pub vin_max: f64,
    /// The output voltage, in volts.
    pub vout: f64,
    /// The largest output current, in amperes.
    pub iout_max: f64,
    /// The peak to peak ripple of the current of the inductor at the largest output current, as a
    /// part of that current (0.3 is 30 %).
    pub ripple_current_ratio: f64,
    /// The peak to peak ripple of the output voltage that is wanted, in volts.
    pub ripple_voltage: f64,
    /// The switching frequency, in hertz.
    pub switching_hz: f64,
}

/// Why a specification cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecError {
    /// A number is not finite or is not above zero.
    NotPositive(&'static str),
    /// The lowest input voltage is above the highest one.
    InputRangeReversed,
    /// A number that must be below one (a duty cycle) or at most one (an efficiency) is not.
    AboveOne(&'static str),
    /// The bulk capacitor cannot give the power for half a period of the line.
    BulkTooSmall,
}

impl SupplySpec {
    /// Checks that every number is finite and above zero and that the input range is not reversed.
    pub fn check(&self) -> Result<(), SpecError> {
        let numbers = [
            ("vin_min", self.vin_min),
            ("vin_max", self.vin_max),
            ("vout", self.vout),
            ("iout_max", self.iout_max),
            ("ripple_current_ratio", self.ripple_current_ratio),
            ("ripple_voltage", self.ripple_voltage),
            ("switching_hz", self.switching_hz),
        ];
        for (name, value) in numbers {
            if !(value.is_finite() && value > 0.0) {
                return Err(SpecError::NotPositive(name));
            }
        }
        if self.vin_min > self.vin_max {
            return Err(SpecError::InputRangeReversed);
        }
        Ok(())
    }
}

/// What kind of result a quantity is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultKind {
    /// Given by a closed formula of the model from the specification.
    Calculated,
    /// A figure that the model gives only approximately.
    Estimated,
    /// A value that the model takes for granted (ideal parts, no losses).
    Assumed,
}

/// Whether a quantity is inside the range of validity of the model that gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Validity {
    /// Inside the range.
    Inside,
    /// Outside the range of the model, for this reason.
    Outside(Reason),
}

/// Why a quantity is outside the range of its model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The duty cycle is outside the range that the model declares.
    DutyOutOfRange,
    /// The ripple of the current is outside the range that the model declares.
    RippleOutOfRange,
    /// The converter would leave continuous conduction below a load current that is in use.
    LeavesContinuousConduction,
    /// The output voltage is not below the lowest input voltage: a buck converter cannot give it.
    OutputNotBelowInput,
    /// The ripple factor is above one: the converter is in discontinuous conduction, where the
    /// formulas of the model do not hold.
    DiscontinuousConduction,
    /// The voltage of the bulk capacitor falls further than the model declares.
    BulkRippleTooLarge,
}

/// The ranges that the buck model declares. They are modelling assumptions and are not verified.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuckRanges {
    /// The lowest and the highest duty cycle the model is taken to hold for.
    pub duty: (f64, f64),
    /// The lowest and the highest ripple ratio the model is taken to hold for.
    pub ripple_ratio: (f64, f64),
    /// The lowest load current at which the converter must still be in continuous conduction, as a
    /// part of the largest output current.
    pub min_load_ratio: f64,
}

/// One quantity of a report.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantity {
    /// The name, a stable identifier.
    pub name: &'static str,
    /// The value.
    pub value: f64,
    /// The unit.
    pub unit: &'static str,
    /// What kind of result it is.
    pub kind: ResultKind,
    /// Whether the model holds for it.
    pub validity: Validity,
}

/// A topology of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Topology {
    /// A linear regulator.
    Linear,
    /// A buck converter (step down).
    Buck,
    /// A boost converter (step up).
    Boost,
    /// A buck-boost converter (the input range straddles the output).
    BuckBoost,
}

/// What the table says about one topology for a specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Advice {
    /// The topology.
    pub topology: Topology,
    /// True when the input range lets the topology give the output.
    pub fits: bool,
}

/// The table of topologies with its criterion on the input range: a linear regulator and a buck
/// converter need the output below the lowest input (a linear regulator also needs its dropout,
/// which a data sheet gives and this table does not know), a boost converter needs it above the
/// highest input, and a buck-boost converter takes any range. Isolated topologies are not in the
/// table: it is about a direct input, and [`design_flyback`] starts from the mains. The table does not choose: it lists, and the person decides.
pub fn topologies(spec: &SupplySpec) -> Vec<Advice> {
    vec![
        Advice {
            topology: Topology::Linear,
            fits: spec.vout < spec.vin_min,
        },
        Advice {
            topology: Topology::Buck,
            fits: spec.vout < spec.vin_min,
        },
        Advice {
            topology: Topology::Boost,
            fits: spec.vout > spec.vin_max,
        },
        Advice {
            topology: Topology::BuckBoost,
            fits: true,
        },
    ]
}

/// The dissipation of a linear regulator at the highest input voltage and the largest output
/// current, in watts, `(Vin max - Vout) Iout`: all of it is heat. `None` when the output is not
/// below the input.
pub fn linear_dissipation_w(spec: &SupplySpec) -> Option<f64> {
    (spec.vout < spec.vin_max).then_some((spec.vin_max - spec.vout) * spec.iout_max)
}

/// The design of a converter.
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    /// The quantities of the report, in a fixed order.
    pub quantities: Vec<Quantity>,
}

impl Design {
    /// The quantity called `name`.
    pub fn get(&self, name: &str) -> Option<&Quantity> {
        self.quantities.iter().find(|q| q.name == name)
    }

    /// True when every quantity is inside the range of its model.
    pub fn all_inside(&self) -> bool {
        self.quantities
            .iter()
            .all(|q| q.validity == Validity::Inside)
    }
}

fn within(value: f64, range: (f64, f64)) -> bool {
    value >= range.0 && value <= range.1
}

/// Designs a buck converter in continuous conduction with ideal parts for `spec`, judging each
/// quantity against `ranges`. The inductor is sized at the highest input voltage, where the ripple
/// of its current is largest for a given inductance.
pub fn design_buck(spec: &SupplySpec, ranges: &BuckRanges) -> Result<Design, SpecError> {
    spec.check()?;
    let duty_min = spec.vout / spec.vin_max;
    let duty_max = spec.vout / spec.vin_min;
    let ripple_a = spec.ripple_current_ratio * spec.iout_max;
    let inductance = spec.vout * (1.0 - duty_min) / (spec.switching_hz * ripple_a);
    let capacitance = ripple_a / (8.0 * spec.switching_hz * spec.ripple_voltage);
    let peak = spec.iout_max + ripple_a / 2.0;
    // the effective value of the current of the input capacitor is largest at half duty, or at the
    // duty nearest to it
    let nearest = 0.5_f64.clamp(duty_min, duty_max).min(1.0);
    let input_rms = spec.iout_max * (nearest * (1.0 - nearest)).sqrt();
    // the converter leaves continuous conduction when the load current falls below half the ripple
    let boundary = ripple_a / 2.0;
    let output_ok = spec.vout < spec.vin_min;
    let duty_validity = if !output_ok {
        Validity::Outside(Reason::OutputNotBelowInput)
    } else if within(duty_min, ranges.duty) && within(duty_max, ranges.duty) {
        Validity::Inside
    } else {
        Validity::Outside(Reason::DutyOutOfRange)
    };
    let ripple_validity = if within(spec.ripple_current_ratio, ranges.ripple_ratio) {
        Validity::Inside
    } else {
        Validity::Outside(Reason::RippleOutOfRange)
    };
    let conduction_validity = if boundary <= ranges.min_load_ratio * spec.iout_max {
        Validity::Inside
    } else {
        Validity::Outside(Reason::LeavesContinuousConduction)
    };
    let q = |name, value, unit, kind, validity| Quantity {
        name,
        value,
        unit,
        kind,
        validity,
    };
    use ResultKind::{Assumed, Calculated};
    Ok(Design {
        quantities: vec![
            q("duty_min", duty_min, "", Assumed, duty_validity),
            q("duty_max", duty_max, "", Assumed, duty_validity),
            q(
                "inductance",
                inductance,
                "H",
                Calculated,
                if ripple_validity == Validity::Inside {
                    duty_validity
                } else {
                    ripple_validity
                },
            ),
            q(
                "inductor_peak_current",
                peak,
                "A",
                Calculated,
                ripple_validity,
            ),
            q(
                "output_capacitance_min",
                capacitance,
                "F",
                Assumed,
                ripple_validity,
            ),
            q(
                "input_capacitor_rms_current",
                input_rms,
                "A",
                Calculated,
                duty_validity,
            ),
            q(
                "continuous_conduction_boundary_current",
                boundary,
                "A",
                Calculated,
                conduction_validity,
            ),
        ],
    })
}

/// The specification of a flyback converter fed from the mains, entered whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlybackSpec {
    /// The lowest voltage of the line, in volts (effective value).
    pub vac_min: f64,
    /// The highest voltage of the line, in volts (effective value).
    pub vac_max: f64,
    /// The frequency of the line, in hertz.
    pub line_hz: f64,
    /// The bulk capacitance after the bridge, in farads.
    pub bulk_capacitance: f64,
    /// The output voltage, in volts.
    pub vout: f64,
    /// The largest output current, in amperes.
    pub iout_max: f64,
    /// The forward drop of the output rectifier, in volts.
    pub diode_drop: f64,
    /// The efficiency that is taken for granted (0.8 is 80 %).
    pub efficiency: f64,
    /// The switching frequency, in hertz.
    pub switching_hz: f64,
    /// The duty cycle at the lowest input and the largest load.
    pub duty_max: f64,
    /// Half of the peak to peak ripple of the current of the primary over its mean during the
    /// on time; 1 is the boundary of continuous conduction.
    pub ripple_factor: f64,
}

impl FlybackSpec {
    /// Checks that every number is finite and above zero, that the range of the line is not
    /// reversed, that the duty cycle is below one and that the efficiency is at most one.
    pub fn check(&self) -> Result<(), SpecError> {
        let numbers = [
            ("vac_min", self.vac_min),
            ("vac_max", self.vac_max),
            ("line_hz", self.line_hz),
            ("bulk_capacitance", self.bulk_capacitance),
            ("vout", self.vout),
            ("iout_max", self.iout_max),
            ("diode_drop", self.diode_drop),
            ("efficiency", self.efficiency),
            ("switching_hz", self.switching_hz),
            ("duty_max", self.duty_max),
            ("ripple_factor", self.ripple_factor),
        ];
        for (name, value) in numbers {
            if !(value.is_finite() && value > 0.0) {
                return Err(SpecError::NotPositive(name));
            }
        }
        if self.vac_min > self.vac_max {
            return Err(SpecError::InputRangeReversed);
        }
        if self.duty_max >= 1.0 {
            return Err(SpecError::AboveOne("duty_max"));
        }
        if self.efficiency > 1.0 {
            return Err(SpecError::AboveOne("efficiency"));
        }
        Ok(())
    }
}

/// The ranges that the flyback model declares. They are modelling assumptions and are not
/// verified.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlybackRanges {
    /// The lowest and the highest duty cycle the model is taken to hold for.
    pub duty: (f64, f64),
    /// The lowest and the highest ripple factor the model is taken to hold for. Above one the
    /// converter is in discontinuous conduction whatever the range says.
    pub ripple_factor: (f64, f64),
    /// The least the valley of the bulk capacitor may be, as a part of its peak at the lowest line.
    pub min_valley_ratio: f64,
}

/// Designs a flyback converter in continuous conduction (or at its boundary) with ideal parts for
/// `spec`, judging each quantity against `ranges`.
pub fn design_flyback(spec: &FlybackSpec, ranges: &FlybackRanges) -> Result<Design, SpecError> {
    spec.check()?;
    let input_power = spec.vout * spec.iout_max / spec.efficiency;
    let peak_low = std::f64::consts::SQRT_2 * spec.vac_min;
    let dc_max = std::f64::consts::SQRT_2 * spec.vac_max;
    // the capacitor alone gives the power for half a period of the line
    let valley_squared = peak_low * peak_low - input_power / (spec.bulk_capacitance * spec.line_hz);
    if valley_squared <= 0.0 {
        return Err(SpecError::BulkTooSmall);
    }
    let dc_min = valley_squared.sqrt();
    let duty = spec.duty_max;
    let reflected = dc_min * duty / (1.0 - duty);
    let turns = reflected / (spec.vout + spec.diode_drop);
    // the mean current of the primary during the on time, and its ripple around it
    let mean_on = input_power / (dc_min * duty);
    let ripple = 2.0 * spec.ripple_factor * mean_on;
    let inductance = dc_min * duty / (ripple * spec.switching_hz);
    let peak = mean_on + ripple / 2.0;
    let square = mean_on * mean_on + ripple * ripple / 12.0;
    let primary_rms = (duty * square).sqrt();
    let secondary_rms = turns * ((1.0 - duty) * square).sqrt();
    let capacitor_rms = (secondary_rms * secondary_rms - spec.iout_max * spec.iout_max)
        .max(0.0)
        .sqrt();

    let bulk_validity = if dc_min / peak_low >= ranges.min_valley_ratio {
        Validity::Inside
    } else {
        Validity::Outside(Reason::BulkRippleTooLarge)
    };
    let duty_validity = if within(duty, ranges.duty) {
        Validity::Inside
    } else {
        Validity::Outside(Reason::DutyOutOfRange)
    };
    let ripple_validity = if spec.ripple_factor > 1.0 {
        Validity::Outside(Reason::DiscontinuousConduction)
    } else if within(spec.ripple_factor, ranges.ripple_factor) {
        Validity::Inside
    } else {
        Validity::Outside(Reason::RippleOutOfRange)
    };
    let first = |a: Validity, b: Validity| if a == Validity::Inside { b } else { a };
    let ratio_validity = first(bulk_validity, duty_validity);
    let current_validity = first(ratio_validity, ripple_validity);
    let q = |name, value, unit, kind, validity| Quantity {
        name,
        value,
        unit,
        kind,
        validity,
    };
    use ResultKind::{Assumed, Calculated, Estimated};
    Ok(Design {
        quantities: vec![
            q("input_power", input_power, "W", Assumed, Validity::Inside),
            q("dc_voltage_max", dc_max, "V", Assumed, Validity::Inside),
            q("dc_voltage_min", dc_min, "V", Estimated, bulk_validity),
            q(
                "reflected_voltage",
                reflected,
                "V",
                Calculated,
                ratio_validity,
            ),
            q("turns_ratio", turns, "", Calculated, ratio_validity),
            q(
                "primary_inductance",
                inductance,
                "H",
                Calculated,
                current_validity,
            ),
            q(
                "primary_peak_current",
                peak,
                "A",
                Calculated,
                current_validity,
            ),
            q(
                "primary_rms_current",
                primary_rms,
                "A",
                Calculated,
                current_validity,
            ),
            // without the spike of the leakage inductance
            q(
                "switch_voltage",
                dc_max + reflected,
                "V",
                Assumed,
                ratio_validity,
            ),
            q(
                "secondary_peak_current",
                turns * peak,
                "A",
                Calculated,
                current_validity,
            ),
            q(
                "secondary_rms_current",
                secondary_rms,
                "A",
                Calculated,
                current_validity,
            ),
            // without the ringing of the winding
            q(
                "diode_reverse_voltage",
                spec.vout + dc_max / turns,
                "V",
                Assumed,
                ratio_validity,
            ),
            q(
                "output_capacitor_rms_current",
                capacitor_rms,
                "A",
                Estimated,
                current_validity,
            ),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SupplySpec {
        SupplySpec {
            vin_min: 10.8,
            vin_max: 13.2,
            vout: 5.0,
            iout_max: 2.0,
            ripple_current_ratio: 0.3,
            ripple_voltage: 0.05,
            switching_hz: 500_000.0,
        }
    }

    fn ranges() -> BuckRanges {
        BuckRanges {
            duty: (0.05, 0.95),
            ripple_ratio: (0.1, 0.6),
            min_load_ratio: 0.5,
        }
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} vs {b}");
    }

    #[test]
    fn the_buck_worked_by_hand() {
        let design = design_buck(&spec(), &ranges()).unwrap();
        // D = 5 / 13.2 and 5 / 10.8; ripple = 0.3 x 2 A = 0.6 A
        near(design.get("duty_min").unwrap().value, 5.0 / 13.2);
        near(design.get("duty_max").unwrap().value, 5.0 / 10.8);
        // L = 5 (1 - 5 / 13.2) / (500 kHz x 0.6 A)
        near(
            design.get("inductance").unwrap().value,
            5.0 * (1.0 - 5.0 / 13.2) / (500_000.0 * 0.6),
        );
        // C = 0.6 / (8 x 500 kHz x 50 mV) = 3 uF
        near(design.get("output_capacitance_min").unwrap().value, 3e-6);
        near(design.get("inductor_peak_current").unwrap().value, 2.3);
        // half duty is out of reach (D is 0.38 to 0.46): the nearest is the highest duty
        let d: f64 = 5.0 / 10.8;
        near(
            design.get("input_capacitor_rms_current").unwrap().value,
            2.0 * (d * (1.0 - d)).sqrt(),
        );
        near(
            design
                .get("continuous_conduction_boundary_current")
                .unwrap()
                .value,
            0.3,
        );
        assert!(design.all_inside());
    }

    #[test]
    fn half_duty_in_reach_gives_the_largest_input_current() {
        let mut s = spec();
        s.vout = 6.0; // D from 0.4545 to 0.5556: half duty is inside
        let design = design_buck(&s, &ranges()).unwrap();
        near(
            design.get("input_capacitor_rms_current").unwrap().value,
            2.0 * 0.5,
        );
    }

    #[test]
    fn a_quantity_says_what_kind_it_is() {
        let design = design_buck(&spec(), &ranges()).unwrap();
        assert_eq!(
            design.get("inductance").unwrap().kind,
            ResultKind::Calculated
        );
        // ideal parts: the ripple of the series resistance of the capacitor is not in it
        assert_eq!(
            design.get("output_capacitance_min").unwrap().kind,
            ResultKind::Assumed
        );
    }

    #[test]
    fn outside_a_range_the_quantity_is_given_with_the_reason() {
        let mut s = spec();
        s.ripple_current_ratio = 0.9;
        let design = design_buck(&s, &ranges()).unwrap();
        assert_eq!(
            design.get("inductor_peak_current").unwrap().validity,
            Validity::Outside(Reason::RippleOutOfRange)
        );
        assert!(!design.all_inside());
        // a load that is allowed to be light needs the converter to stay continuous
        let light = BuckRanges {
            min_load_ratio: 0.1,
            ..ranges()
        };
        let design = design_buck(&spec(), &light).unwrap();
        assert_eq!(
            design
                .get("continuous_conduction_boundary_current")
                .unwrap()
                .validity,
            Validity::Outside(Reason::LeavesContinuousConduction)
        );
        // an output that is not below the input
        let mut s = spec();
        s.vout = 12.0;
        let design = design_buck(&s, &ranges()).unwrap();
        assert_eq!(
            design.get("duty_max").unwrap().validity,
            Validity::Outside(Reason::OutputNotBelowInput)
        );
    }

    #[test]
    fn the_specification_is_entered_whole_and_checked() {
        for (broken, expected) in [
            (
                SupplySpec {
                    vout: 0.0,
                    ..spec()
                },
                SpecError::NotPositive("vout"),
            ),
            (
                SupplySpec {
                    switching_hz: f64::NAN,
                    ..spec()
                },
                SpecError::NotPositive("switching_hz"),
            ),
            (
                SupplySpec {
                    vin_min: 14.0,
                    ..spec()
                },
                SpecError::InputRangeReversed,
            ),
        ] {
            assert_eq!(broken.check(), Err(expected));
            assert_eq!(design_buck(&broken, &ranges()), Err(expected));
        }
    }

    #[test]
    fn the_table_of_topologies_lists_and_does_not_choose() {
        let table = topologies(&spec());
        let fits: Vec<(Topology, bool)> = table.iter().map(|a| (a.topology, a.fits)).collect();
        assert_eq!(
            fits,
            [
                (Topology::Linear, true),
                (Topology::Buck, true),
                (Topology::Boost, false),
                (Topology::BuckBoost, true)
            ]
        );
        let up = SupplySpec {
            vout: 24.0,
            ..spec()
        };
        let fits: Vec<bool> = topologies(&up).iter().map(|a| a.fits).collect();
        assert_eq!(fits, [false, false, true, true]);
    }

    #[test]
    fn a_linear_regulator_turns_the_whole_drop_into_heat() {
        near(linear_dissipation_w(&spec()).unwrap(), (13.2 - 5.0) * 2.0);
        let up = SupplySpec {
            vout: 24.0,
            ..spec()
        };
        assert_eq!(linear_dissipation_w(&up), None);
    }

    fn mains() -> FlybackSpec {
        FlybackSpec {
            vac_min: 90.0,
            vac_max: 264.0,
            line_hz: 50.0,
            bulk_capacitance: 100e-6,
            vout: 12.0,
            iout_max: 2.0,
            diode_drop: 0.5,
            efficiency: 0.8,
            switching_hz: 100_000.0,
            duty_max: 0.45,
            ripple_factor: 0.5,
        }
    }

    fn mains_ranges() -> FlybackRanges {
        FlybackRanges {
            duty: (0.1, 0.5),
            ripple_factor: (0.25, 1.0),
            min_valley_ratio: 0.7,
        }
    }

    #[test]
    fn the_flyback_worked_by_hand() {
        let design = design_flyback(&mains(), &mains_ranges()).unwrap();
        let v = |name: &str| design.get(name).unwrap().value;
        // 24 W out at 80 %, and 30 W / (100 uF x 50 Hz) = 6000 V^2 off the peak of 90 V
        near(v("input_power"), 30.0);
        near(v("dc_voltage_max"), 264.0 * 2.0_f64.sqrt());
        near(v("dc_voltage_min"), (2.0 * 90.0 * 90.0 - 6000.0_f64).sqrt());
        let dc_min = v("dc_voltage_min");
        near(v("reflected_voltage"), dc_min * 0.45 / 0.55);
        near(v("turns_ratio"), v("reflected_voltage") / 12.5);
        // the energy of one period, taken between the two ends of the ramp, is the input power
        let peak = v("primary_peak_current");
        let low = peak / 3.0; // ripple factor 0.5: the ramp goes from 0.5 to 1.5 times the mean
        near(
            0.5 * v("primary_inductance") * (peak * peak - low * low) * 100_000.0,
            30.0,
        );
        // the volts times seconds of the primary are the same on and off
        near(dc_min * 0.45, v("turns_ratio") * 12.5 * 0.55);
        near(v("secondary_peak_current"), v("turns_ratio") * peak);
        near(
            v("switch_voltage"),
            v("dc_voltage_max") + v("reflected_voltage"),
        );
        near(
            v("diode_reverse_voltage"),
            12.0 + v("dc_voltage_max") / v("turns_ratio"),
        );
        assert!(design.all_inside());
    }

    #[test]
    fn a_flyback_outside_its_model_says_why() {
        let mut s = mains();
        s.ripple_factor = 1.5;
        let design = design_flyback(&s, &mains_ranges()).unwrap();
        assert_eq!(
            design.get("primary_inductance").unwrap().validity,
            Validity::Outside(Reason::DiscontinuousConduction)
        );
        let mut s = mains();
        s.bulk_capacitance = 47e-6;
        let design = design_flyback(&s, &mains_ranges()).unwrap();
        assert_eq!(
            design.get("turns_ratio").unwrap().validity,
            Validity::Outside(Reason::BulkRippleTooLarge)
        );
        let mut s = mains();
        s.bulk_capacitance = 10e-6;
        assert_eq!(
            design_flyback(&s, &mains_ranges()),
            Err(SpecError::BulkTooSmall)
        );
        let mut s = mains();
        s.duty_max = 1.0;
        assert_eq!(s.check(), Err(SpecError::AboveOne("duty_max")));
        let mut s = mains();
        s.efficiency = 1.2;
        assert_eq!(s.check(), Err(SpecError::AboveOne("efficiency")));
    }
}
