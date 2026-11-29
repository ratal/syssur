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
