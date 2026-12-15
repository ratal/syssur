//! Lightweight Chapter 9 §9.8 Quantities & Units parser/converter.
//! Recognizes bracketed SysML v2 quantity expressions such as `4800 [mm]`,
//! `10 [ft]`, `100 [degC]`, `12.75 [km / L]`, `60 [mi / h]`, and normalizes
//! them to SI hints or integer micrometers (for `GeometryItem`).

/// Parses a bracketed quantity expression (`<number> [<unit>]`) into `(value, unit_str)`.
fn split_quantity(expr: &str) -> Option<(f64, &str)> {
    let trimmed = expr.trim();
    let open = trimmed.find('[')?;
    let close = trimmed.rfind(']')?;
    if close <= open {
        return None;
    }
    let num_str = trimmed[..open].trim().replace('_', "");
    let value: f64 = num_str.parse().ok()?;
    let unit = trimmed[open + 1..close].trim();
    if unit.is_empty() {
        return None;
    }
    Some((value, unit))
}

fn clean_unit(unit: &str) -> String {
    unit.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Converts a length expression (`4800 [mm]`, `1.8 [m]`, `12 [in]`, `6 [ft]`, or bare number in m)
/// to integer micrometers (`i64`) for exact storage in `GeometryItem`.
pub fn parse_length_to_micrometers(expr: &str) -> Option<i64> {
    if let Some((val, raw_unit)) = split_quantity(expr) {
        let u = clean_unit(raw_unit);
        let factor_um = match u.as_str() {
            "um" | "µm" | "μm" => 1.0,
            "mm" => 1_000.0,
            "cm" => 10_000.0,
            "dm" => 100_000.0,
            "m" => 1_000_000.0,
            "km" => 1_000_000_000.0,
            "in" => 25_400.0,
            "ft" => 304_800.0,
            "yd" => 914_400.0,
            "mi" => 1_609_344_000.0,
            _ => return None,
        };
        let um = (val * factor_um).round();
        if um.is_finite() {
            return Some(um as i64);
        }
        return None;
    }
    let bare = expr.trim().replace('_', "");
    if let Ok(meters) = bare.parse::<f64>() {
        if meters.is_finite() {
            return Some((meters * 1_000_000.0).round() as i64);
        }
    }
    None
}

fn fmt_si(val: f64, unit: &str) -> String {
    let abs = val.abs();
    let s = if abs != 0.0 && !(1e-3..1e6).contains(&abs) {
        format!("{val:.4e}")
    } else {
        let rounded = format!("{val:.4}");
        rounded
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    format!("{s} {unit}")
}

/// Converts a SysML v2 bracketed quantity expression into a concise SI hint string
/// (for display in Inspector Details and Grid View tables).
pub fn parse_quantity_to_si_hint(expr: &str) -> Option<String> {
    let (val, raw_unit) = split_quantity(expr)?;
    let u = clean_unit(raw_unit);
    let hint = match u.as_str() {
        // Length -> m
        "um" | "µm" | "μm" => fmt_si(val * 1e-6, "m"),
        "mm" => fmt_si(val * 1e-3, "m"),
        "cm" => fmt_si(val * 1e-2, "m"),
        "dm" => fmt_si(val * 1e-1, "m"),
        "m" => return None, // already SI base
        "km" => fmt_si(val * 1e3, "m"),
        "in" => fmt_si(val * 0.0254, "m"),
        "ft" => fmt_si(val * 0.3048, "m"),
        "yd" => fmt_si(val * 0.9144, "m"),
        "mi" => fmt_si(val * 1609.344, "m"),

        // Mass -> kg
        "mg" => fmt_si(val * 1e-6, "kg"),
        "g" => fmt_si(val * 1e-3, "kg"),
        "kg" => return None,
        "t" | "Mg" => fmt_si(val * 1e3, "kg"),
        "lb" | "lbm" => fmt_si(val * 0.45359237, "kg"),

        // Time -> s
        "ms" => fmt_si(val * 1e-3, "s"),
        "us" | "µs" => fmt_si(val * 1e-6, "s"),
        "s" => return None,
        "min" => fmt_si(val * 60.0, "s"),
        "h" | "hr" => fmt_si(val * 3600.0, "s"),
        "d" => fmt_si(val * 86400.0, "s"),

        // Temperature -> K
        "degC" | "°C" | "C" => fmt_si(val + 273.15, "K"),
        "degF" | "°F" => fmt_si((val - 32.0) * (5.0 / 9.0) + 273.15, "K"),
        "K" => return None,

        // Angle -> rad
        "deg" | "°" => fmt_si(val * std::f64::consts::PI / 180.0, "rad"),
        "rad" => return None,

        // Speed -> m/s
        "km / h" | "km/h" | "kph" => fmt_si(val / 3.6, "m/s"),
        "mi / h" | "mi/h" | "mph" => fmt_si(val * 0.44704, "m/s"),
        "m / s" | "m/s" => return None,

        // Volume / Flow / Economy -> SI
        "L" | "l" => fmt_si(val * 1e-3, "m^3"),
        "gal" => fmt_si(val * 0.003785411784, "m^3"),
        "km / L" | "km/L" => fmt_si(val * 1e6, "m^-2"),

        // Force, Pressure, Energy, Power -> SI
        "kN" => fmt_si(val * 1e3, "N"),
        "lbf" => fmt_si(val * 4.4482216152605, "N"),
        "kPa" => fmt_si(val * 1e3, "Pa"),
        "MPa" => fmt_si(val * 1e6, "Pa"),
        "bar" => fmt_si(val * 1e5, "Pa"),
        "psi" => fmt_si(val * 6894.757293168, "Pa"),
        "kJ" => fmt_si(val * 1e3, "J"),
        "MJ" => fmt_si(val * 1e6, "J"),
        "kWh" => fmt_si(val * 3.6e6, "J"),
        "kW" => fmt_si(val * 1e3, "W"),
        "MW" => fmt_si(val * 1e6, "W"),
        "hp" => fmt_si(val * 745.69987158227, "W"),

        // Frequency -> Hz
        "kHz" => fmt_si(val * 1e3, "Hz"),
        "MHz" => fmt_si(val * 1e6, "Hz"),
        "GHz" => fmt_si(val * 1e9, "Hz"),
        "rpm" => fmt_si(val / 60.0, "Hz"),

        _ => return None,
    };
    Some(hint)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnitDimension {
    Length,
    Mass,
    Time,
    Temperature,
    Angle,
    Speed,
    Volume,
    Force,
    Pressure,
    Energy,
    Power,
    Frequency,
}

impl UnitDimension {
    fn label(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::Mass => "mass",
            Self::Time => "time",
            Self::Temperature => "temperature",
            Self::Angle => "angle",
            Self::Speed => "speed",
            Self::Volume => "volume",
            Self::Force => "force",
            Self::Pressure => "pressure",
            Self::Energy => "energy",
            Self::Power => "power",
            Self::Frequency => "frequency",
        }
    }
}

fn unit_to_si_transform(unit: &str) -> Option<(UnitDimension, f64, f64)> {
    // Returns (dimension, scale_to_si, offset_to_si) where si = val * scale + offset
    let u = clean_unit(unit);
    let spec = match u.as_str() {
        // Length -> m
        "um" | "µm" | "μm" => (UnitDimension::Length, 1e-6, 0.0),
        "mm" => (UnitDimension::Length, 1e-3, 0.0),
        "cm" => (UnitDimension::Length, 1e-2, 0.0),
        "dm" => (UnitDimension::Length, 1e-1, 0.0),
        "m" => (UnitDimension::Length, 1.0, 0.0),
        "km" => (UnitDimension::Length, 1e3, 0.0),
        "in" => (UnitDimension::Length, 0.0254, 0.0),
        "ft" => (UnitDimension::Length, 0.3048, 0.0),
        "yd" => (UnitDimension::Length, 0.9144, 0.0),
        "mi" => (UnitDimension::Length, 1609.344, 0.0),

        // Mass -> kg
        "mg" => (UnitDimension::Mass, 1e-6, 0.0),
        "g" => (UnitDimension::Mass, 1e-3, 0.0),
        "kg" => (UnitDimension::Mass, 1.0, 0.0),
        "t" | "Mg" => (UnitDimension::Mass, 1e3, 0.0),
        "lb" | "lbm" => (UnitDimension::Mass, 0.45359237, 0.0),

        // Time -> s
        "us" | "µs" => (UnitDimension::Time, 1e-6, 0.0),
        "ms" => (UnitDimension::Time, 1e-3, 0.0),
        "s" => (UnitDimension::Time, 1.0, 0.0),
        "min" => (UnitDimension::Time, 60.0, 0.0),
        "h" | "hr" => (UnitDimension::Time, 3600.0, 0.0),
        "d" => (UnitDimension::Time, 86400.0, 0.0),

        // Temperature -> K
        "degC" | "°C" | "C" => (UnitDimension::Temperature, 1.0, 273.15),
        "degF" | "°F" | "F" => (
            UnitDimension::Temperature,
            5.0 / 9.0,
            273.15 - 32.0 * (5.0 / 9.0),
        ),
        "K" => (UnitDimension::Temperature, 1.0, 0.0),

        // Angle -> rad
        "deg" | "°" => (UnitDimension::Angle, std::f64::consts::PI / 180.0, 0.0),
        "rad" => (UnitDimension::Angle, 1.0, 0.0),

        // Speed -> m/s
        "m / s" | "m/s" => (UnitDimension::Speed, 1.0, 0.0),
        "km / h" | "km/h" | "kph" => (UnitDimension::Speed, 1.0 / 3.6, 0.0),
        "mi / h" | "mi/h" | "mph" => (UnitDimension::Speed, 0.44704, 0.0),

        // Volume -> m^3
        "m^3" => (UnitDimension::Volume, 1.0, 0.0),
        "L" | "l" => (UnitDimension::Volume, 1e-3, 0.0),
        "gal" => (UnitDimension::Volume, 0.003785411784, 0.0),

        // Force -> N
        "N" => (UnitDimension::Force, 1.0, 0.0),
        "kN" => (UnitDimension::Force, 1e3, 0.0),
        "lbf" => (UnitDimension::Force, 4.4482216152605, 0.0),

        // Pressure -> Pa
        "Pa" => (UnitDimension::Pressure, 1.0, 0.0),
        "kPa" => (UnitDimension::Pressure, 1e3, 0.0),
        "MPa" => (UnitDimension::Pressure, 1e6, 0.0),
        "bar" => (UnitDimension::Pressure, 1e5, 0.0),
        "psi" => (UnitDimension::Pressure, 6894.757293168, 0.0),

        // Energy -> J
        "J" => (UnitDimension::Energy, 1.0, 0.0),
        "kJ" => (UnitDimension::Energy, 1e3, 0.0),
        "MJ" => (UnitDimension::Energy, 1e6, 0.0),
        "kWh" => (UnitDimension::Energy, 3.6e6, 0.0),

        // Power -> W
        "W" => (UnitDimension::Power, 1.0, 0.0),
        "kW" => (UnitDimension::Power, 1e3, 0.0),
        "MW" => (UnitDimension::Power, 1e6, 0.0),
        "hp" => (UnitDimension::Power, 745.69987158227, 0.0),

        // Frequency -> Hz
        "Hz" => (UnitDimension::Frequency, 1.0, 0.0),
        "kHz" => (UnitDimension::Frequency, 1e3, 0.0),
        "MHz" => (UnitDimension::Frequency, 1e6, 0.0),
        "GHz" => (UnitDimension::Frequency, 1e9, 0.0),
        "rpm" => (UnitDimension::Frequency, 1.0 / 60.0, 0.0),

        _ => return None,
    };
    Some(spec)
}

/// Converts a scalar quantity between two compatible units.
pub fn convert_unit_quantity(value: f64, from_unit: &str, to_unit: &str) -> Result<f64, String> {
    if !value.is_finite() {
        return Err("Input value must be finite".to_string());
    }
    let (from_dim, from_scale, from_off) = unit_to_si_transform(from_unit)
        .ok_or_else(|| format!("Unknown source unit '{from_unit}'"))?;
    let (to_dim, to_scale, to_off) =
        unit_to_si_transform(to_unit).ok_or_else(|| format!("Unknown target unit '{to_unit}'"))?;
    if from_dim != to_dim {
        return Err(format!(
            "Incompatible dimensions: '{}' ({}) vs '{}' ({})",
            from_unit,
            from_dim.label(),
            to_unit,
            to_dim.label()
        ));
    }
    let si_val = value * from_scale + from_off;
    Ok((si_val - to_off) / to_scale)
}

/// Grouped list of supported units by physical dimension for UI selectors.
pub fn supported_units_by_dimension() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        (
            "Length",
            &["um", "mm", "cm", "dm", "m", "km", "in", "ft", "yd", "mi"],
        ),
        ("Mass", &["mg", "g", "kg", "t", "lb"]),
        ("Time", &["us", "ms", "s", "min", "h", "d"]),
        ("Temperature", &["degC", "degF", "K"]),
        ("Angle", &["deg", "rad"]),
        ("Speed", &["m/s", "km/h", "mi/h"]),
        ("Volume", &["m^3", "L", "gal"]),
        ("Force", &["N", "kN", "lbf"]),
        ("Pressure", &["Pa", "kPa", "MPa", "bar", "psi"]),
        ("Energy", &["J", "kJ", "MJ", "kWh"]),
        ("Power", &["W", "kW", "MW", "hp"]),
        ("Frequency", &["Hz", "kHz", "MHz", "GHz", "rpm"]),
    ]
}
