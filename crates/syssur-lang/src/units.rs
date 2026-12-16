//! Lightweight Chapter 9 §9.8 Quantities & Units parser/converter.
//! Recognizes bracketed SysML v2 quantity expressions such as `4800 [mm]`,
//! `10 [ft]`, `100 [degC]`, `12.75 [km / L]`, `60 [mi / h]`, and normalizes
//! them to SI hints or integer micrometers (for `GeometryItem`).

struct ArithParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ArithParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_add_sub(&mut self) -> Option<f64> {
        let mut lhs = self.parse_mul_div()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    lhs += self.parse_mul_div()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    lhs -= self.parse_mul_div()?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_mul_div(&mut self) -> Option<f64> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    lhs *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'(' => {
                self.pos += 1;
                let v = self.parse_add_sub()?;
                if self.peek() != Some(b')') {
                    return None;
                }
                self.pos += 1;
                Some(v)
            }
            b'0'..=b'9' | b'.' => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_digit()
                        || self.bytes[self.pos] == b'.'
                        || self.bytes[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                if self.pos < self.bytes.len()
                    && (self.bytes[self.pos] == b'e' || self.bytes[self.pos] == b'E')
                {
                    self.pos += 1;
                    if self.pos < self.bytes.len()
                        && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
                    {
                        self.pos += 1;
                    }
                    while self.pos < self.bytes.len()
                        && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'_')
                    {
                        self.pos += 1;
                    }
                }
                let raw = std::str::from_utf8(&self.bytes[start..self.pos])
                    .ok()?
                    .replace('_', "");
                raw.parse::<f64>().ok()
            }
            b'p' | b'P' => {
                let rem = std::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                if rem.len() >= 2 && rem[..2].eq_ignore_ascii_case("pi") {
                    let after = self.pos + 2;
                    if after == self.bytes.len()
                        || !(self.bytes[after].is_ascii_alphanumeric() || self.bytes[after] == b'_')
                    {
                        self.pos = after;
                        return Some(std::f64::consts::PI);
                    }
                }
                None
            }
            _ => None,
        }
    }
}

/// Evaluates a simple scalar arithmetic expression (`+`, `-`, `*`, `/`, unary `-`, parentheses, `pi`).
pub fn eval_arith_expr(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parser = ArithParser::new(trimmed);
    let val = parser.parse_add_sub()?;
    parser.skip_ws();
    if parser.pos == parser.bytes.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

/// Parses a bracketed quantity expression (`<arith-expr> [<unit>]`) into `(value, unit_str)`.
fn split_quantity(expr: &str) -> Option<(f64, &str)> {
    let trimmed = expr.trim();
    if !trimmed.ends_with(']') {
        return None;
    }
    let open = trimmed.find('[')?;
    let close = trimmed.rfind(']')?;
    // Ensure there is only one bracket pair and it is the trailing unit bracket.
    if close <= open || close != trimmed.len() - 1 || trimmed[open + 1..close].contains('[') {
        return None;
    }
    let num_part = trimmed[..open].trim();
    let value = eval_arith_expr(num_part)?;
    let unit = trimmed[open + 1..close].trim();
    if unit.is_empty() {
        return None;
    }
    Some((value, unit))
}

fn clean_unit(unit: &str) -> String {
    let collapsed = unit.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(&collapsed)
        .trim()
        .to_string()
}

/// Returns the conversion factor from a length unit to micrometers (`µm`), if recognized.
pub fn length_unit_factor_um(unit: &str) -> Option<f64> {
    let u = clean_unit(unit);
    let factor = match u.as_str() {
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
    Some(factor)
}

/// Converts a length expression (`4800 [mm]`, `22/2*25.4 + 110 [mm]`, `1.8 [m]`, `12 [in]`,
/// or bare arithmetic expression in `default_unit`) to integer micrometers (`i64`).
pub fn parse_length_with_default_unit_um(expr: &str, default_unit: &str) -> Option<i64> {
    if let Some((val, raw_unit)) = split_quantity(expr) {
        let factor_um = length_unit_factor_um(raw_unit)?;
        let um = (val * factor_um).round();
        if um.is_finite() {
            return Some(um as i64);
        }
        return None;
    }
    if let Some(val) = eval_arith_expr(expr) {
        let factor_um = length_unit_factor_um(default_unit)?;
        let um = (val * factor_um).round();
        if um.is_finite() {
            return Some(um as i64);
        }
    }
    None
}

/// Converts a length expression (`4800 [mm]`, `22/2*25.4 + 110 [mm]`, `1.8 [m]`, `12 [in]`,
/// or bare number in meters) to integer micrometers (`i64`) for exact storage in `GeometryItem`.
pub fn parse_length_to_micrometers(expr: &str) -> Option<i64> {
    parse_length_with_default_unit_um(expr, "m")
}

/// Parses a SysML v2 angle expression (`-90['°']`, `90 [deg]`, `1.5708 [rad]`, or bare degrees)
/// into degrees.
pub fn parse_angle_degrees(expr: &str) -> Option<f64> {
    if let Some((val, raw_unit)) = split_quantity(expr) {
        let u = clean_unit(raw_unit);
        return match u.as_str() {
            "°" | "deg" | "degree" | "degrees" => Some(val),
            "rad" | "radian" | "radians" => Some(val.to_degrees()),
            _ => None,
        };
    }
    eval_arith_expr(expr)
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
