// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-autoroute/src/config.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings of the autorouter, read from `config/autoroute_native.cfg` (which is also the
//! default built into the program). The file is strict: a key the program does not know, a key
//! written twice, a line that is not `key = value` and a value out of range are refused with the
//! code `PHOENIX-AROUTE-001`. A line that is left out keeps the default. Every pitch, penalty and
//! limit is here and not in the code; the limits count nodes and passes, never time.

use std::collections::BTreeMap;

use crate::codes::{AutorouteError, SETTINGS_INVALID};

/// The largest settings file that is read, in bytes.
pub const MAX_CONFIG_BYTES: usize = 1 << 16;

/// In which order the nets are routed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetOrder {
    /// The nets whose connections are shortest in total first.
    Shortest,
    /// The nets with the widest tracks first, then the shortest.
    Widest,
    /// The nets named in `critical_nets` first, then the shortest.
    Critical,
}

impl NetOrder {
    /// The word of the settings file.
    pub fn word(self) -> &'static str {
        match self {
            NetOrder::Shortest => "shortest",
            NetOrder::Widest => "widest",
            NetOrder::Critical => "critical",
        }
    }

    fn from_word(word: &str) -> Option<NetOrder> {
        match word {
            "shortest" => Some(NetOrder::Shortest),
            "widest" => Some(NetOrder::Widest),
            "critical" => Some(NetOrder::Critical),
            _ => None,
        }
    }
}

/// The settings of the autorouter. Lengths are in nanometres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutorouteConfig {
    /// The pitch of the routing grid.
    pub grid_nm: i64,
    /// The pitch of a second, finer grid that the connections left unrouted are tried on (0: no
    /// second pass); when it is not 0 it is smaller than `grid_nm`.
    pub refine_grid_nm: i64,
    /// The order of the nets.
    pub order: NetOrder,
    /// The nets that go first with the order `critical`, by name.
    pub critical_nets: Vec<String>,
    /// Whether tracks may run at 45 degrees.
    pub diagonal: bool,
    /// The cost of one corner.
    pub corner_penalty_nm: i64,
    /// The cost of one via.
    pub via_penalty_nm: i64,
    /// How much more a step against the preferred direction of its layer costs, in percent.
    pub wrong_way_percent: i64,
    /// The cost of a step through the copper of another net when rip-up looks for the nets that
    /// are in the way.
    pub ripup_penalty_nm: i64,
    /// The cost added to a node of a route that was torn up, for each time it was.
    pub history_penalty_nm: i64,
    /// The most nodes one search may expand.
    pub max_expansions_per_search: u64,
    /// The most nodes all the searches of a run may expand.
    pub max_expansions_total: u64,
    /// The most times a route is torn up to make room for another.
    pub max_ripup_iterations: u32,
    /// The most times one connection may be torn up.
    pub max_rips_per_connection: u32,
    /// The most routes that may be torn up to make room for one connection that is left after
    /// the run, all of which must find a way again (0: the connections left are not tried so).
    pub rescue_rips: u32,
    /// The most times the connections left after the run are tried that way.
    pub rescue_passes: u32,
    /// The most nodes the searches that make room may expand, in all.
    pub rescue_max_expansions: u64,
    /// The most nodes one of those searches may expand.
    pub rescue_search_expansions: u64,
    /// The most nodes of the grid (nodes of one layer times layers).
    pub max_nodes: u64,
    /// The most connections of a run.
    pub max_connections: usize,
    /// How many places near a pad are tried as the start or the end of a track.
    pub terminal_candidates: usize,
    /// How far from a pad, in grid pitches beyond its size, those places are looked for.
    pub terminal_radius_cells: i64,
    /// The most passes over the routed connections after the run, each of which routes a
    /// connection again with all the others in place and keeps the new way when it costs less
    /// (shorter, with fewer vias or corners); 0: none.
    pub optimize_passes: u32,
    /// Whether the copper zones of other nets are obstacles.
    pub zones_block: bool,
    /// Whether a via may be put on a pad.
    pub via_in_pad: bool,
    /// How far, in nanometres, an existing via of the net may be from the nearest node of the
    /// grid and still be used as a change of layer (0: only a via exactly on a node).
    pub via_snap_nm: i64,
    /// Whether a differential pair that is asked for may cross layers, with one via for each
    /// track side by side, when the ends of the pair have no layer in common.
    pub couple_via: bool,
    /// The most changes of layer a differential pair that is asked for may make (1: the pair
    /// crosses once, as before; more only with `couple_via`).
    pub couple_layers_max: u32,
    /// The weight of a net in percent, by name (`net_weight.NAME`): 100 is the default of every
    /// net. A net of more weight is routed first and its vias and corners cost more.
    pub net_weight: BTreeMap<String, i64>,
    /// The weight in percent of every net of a net class of the rules, by class name
    /// (`net_class_weight.CLASS`); the weight of the net itself wins over the one of its class.
    pub class_weight: BTreeMap<String, i64>,
    /// The most nodes the searches for one net may expand in all (0: no limit).
    pub max_expansions_per_net: u64,
    /// The same limit for the nets named here (`net_max_expansions.NAME`), instead of
    /// `max_expansions_per_net`.
    pub net_max_expansions: BTreeMap<String, u64>,
}

/// The weight of a net that no setting names, in percent.
pub const DEFAULT_WEIGHT: i64 = 100;

impl Default for AutorouteConfig {
    /// The values of `config/autoroute_native.cfg`.
    fn default() -> Self {
        AutorouteConfig {
            grid_nm: 250_000,
            refine_grid_nm: 0,
            order: NetOrder::Shortest,
            critical_nets: Vec::new(),
            diagonal: true,
            corner_penalty_nm: 200_000,
            via_penalty_nm: 3_000_000,
            wrong_way_percent: 50,
            ripup_penalty_nm: 20_000_000,
            history_penalty_nm: 1_000_000,
            max_expansions_per_search: 400_000,
            max_expansions_total: 60_000_000,
            max_ripup_iterations: 40,
            max_rips_per_connection: 4,
            rescue_rips: 20,
            rescue_passes: 4,
            rescue_max_expansions: 20_000_000,
            rescue_search_expansions: 50_000,
            max_nodes: 8_000_000,
            max_connections: 20_000,
            terminal_candidates: 6,
            terminal_radius_cells: 4,
            optimize_passes: 2,
            zones_block: true,
            via_in_pad: false,
            via_snap_nm: 0,
            couple_via: false,
            couple_layers_max: 1,
            net_weight: BTreeMap::new(),
            class_weight: BTreeMap::new(),
            max_expansions_per_net: 0,
            net_max_expansions: BTreeMap::new(),
        }
    }
}

fn fail(line: usize, message: &str) -> AutorouteError {
    AutorouteError::new(SETTINGS_INVALID, format!("line {line}: {message}"))
}

fn int_in(value: &str, lo: i64, hi: i64) -> Option<i64> {
    value.parse::<i64>().ok().filter(|n| (lo..=hi).contains(n))
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl AutorouteConfig {
    /// Reads the settings from the text of a file.
    pub fn parse(text: &str) -> Result<AutorouteConfig, AutorouteError> {
        if text.len() > MAX_CONFIG_BYTES {
            return Err(AutorouteError::new(
                SETTINGS_INVALID,
                format!("the file is larger than {MAX_CONFIG_BYTES} bytes"),
            ));
        }
        let mut c = AutorouteConfig::default();
        let mut seen: Vec<&str> = Vec::new();
        let mut refine_line = 0;
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                return Err(fail(line, "not key = value"));
            };
            let (key, value) = (key.trim(), value.trim());
            if seen.contains(&key) {
                return Err(fail(line, &format!("{key} is written twice")));
            }
            seen.push(key);
            let bad = || fail(line, &format!("the value of {key} is not valid"));
            match key {
                "grid_nm" => c.grid_nm = int_in(value, 1_000, 5_000_000).ok_or_else(bad)?,
                "refine_grid_nm" => {
                    c.refine_grid_nm = int_in(value, 0, 5_000_000).ok_or_else(bad)?;
                    refine_line = line;
                }
                "order" => c.order = NetOrder::from_word(value).ok_or_else(bad)?,
                "critical_nets" => {
                    c.critical_nets = value
                        .split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                "diagonal" => c.diagonal = flag(value).ok_or_else(bad)?,
                "corner_penalty_nm" => {
                    c.corner_penalty_nm = int_in(value, 0, 100_000_000).ok_or_else(bad)?;
                }
                "via_penalty_nm" => {
                    c.via_penalty_nm = int_in(value, 0, 1_000_000_000).ok_or_else(bad)?;
                }
                "wrong_way_percent" => {
                    c.wrong_way_percent = int_in(value, 0, 1000).ok_or_else(bad)?;
                }
                "ripup_penalty_nm" => {
                    c.ripup_penalty_nm = int_in(value, 0, 1_000_000_000).ok_or_else(bad)?;
                }
                "history_penalty_nm" => {
                    c.history_penalty_nm = int_in(value, 0, 100_000_000).ok_or_else(bad)?;
                }
                "max_expansions_per_search" => {
                    c.max_expansions_per_search =
                        int_in(value, 1, 1_000_000_000).ok_or_else(bad)? as u64;
                }
                "max_expansions_total" => {
                    c.max_expansions_total =
                        int_in(value, 1, 100_000_000_000).ok_or_else(bad)? as u64;
                }
                "max_ripup_iterations" => {
                    c.max_ripup_iterations = int_in(value, 0, 1_000_000).ok_or_else(bad)? as u32;
                }
                "max_rips_per_connection" => {
                    c.max_rips_per_connection = int_in(value, 0, 1000).ok_or_else(bad)? as u32;
                }
                "rescue_rips" => {
                    c.rescue_rips = int_in(value, 0, 1_000).ok_or_else(bad)? as u32;
                }
                "rescue_passes" => {
                    c.rescue_passes = int_in(value, 0, 64).ok_or_else(bad)? as u32;
                }
                "rescue_max_expansions" => {
                    c.rescue_max_expansions =
                        int_in(value, 0, 100_000_000_000).ok_or_else(bad)? as u64;
                }
                "rescue_search_expansions" => {
                    c.rescue_search_expansions =
                        int_in(value, 1, 1_000_000_000).ok_or_else(bad)? as u64;
                }
                "max_nodes" => {
                    c.max_nodes = int_in(value, 1, 1_000_000_000).ok_or_else(bad)? as u64;
                }
                "max_connections" => {
                    c.max_connections = int_in(value, 1, 10_000_000).ok_or_else(bad)? as usize;
                }
                "terminal_candidates" => {
                    c.terminal_candidates = int_in(value, 1, 64).ok_or_else(bad)? as usize;
                }
                "terminal_radius_cells" => {
                    c.terminal_radius_cells = int_in(value, 0, 64).ok_or_else(bad)?;
                }
                "optimize_passes" => {
                    c.optimize_passes = int_in(value, 0, 8).ok_or_else(bad)? as u32;
                }
                "zones_block" => c.zones_block = flag(value).ok_or_else(bad)?,
                "via_in_pad" => c.via_in_pad = flag(value).ok_or_else(bad)?,
                "via_snap_nm" => c.via_snap_nm = int_in(value, 0, 5_000_000).ok_or_else(bad)?,
                "couple_via" => c.couple_via = flag(value).ok_or_else(bad)?,
                "couple_layers_max" => {
                    c.couple_layers_max = int_in(value, 1, 8).ok_or_else(bad)? as u32;
                }
                "max_expansions_per_net" => {
                    c.max_expansions_per_net =
                        int_in(value, 0, 100_000_000_000).ok_or_else(bad)? as u64;
                }
                _ => {
                    let named = |prefix: &str| {
                        key.strip_prefix(prefix)
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                    };
                    if let Some(name) = named("net_weight.") {
                        let w = int_in(value, 1, 10_000).ok_or_else(bad)?;
                        c.net_weight.insert(name.to_owned(), w);
                    } else if let Some(name) = named("net_class_weight.") {
                        let w = int_in(value, 1, 10_000).ok_or_else(bad)?;
                        c.class_weight.insert(name.to_owned(), w);
                    } else if let Some(name) = named("net_max_expansions.") {
                        let n = int_in(value, 1, 100_000_000_000).ok_or_else(bad)? as u64;
                        c.net_max_expansions.insert(name.to_owned(), n);
                    } else {
                        return Err(fail(line, &format!("unknown key {key}")));
                    }
                }
            }
        }
        // a second grid that is not finer than the first would route nothing more
        if c.refine_grid_nm != 0 && !(1_000..c.grid_nm).contains(&c.refine_grid_nm) {
            return Err(fail(
                refine_line,
                "refine_grid_nm must be 0 or from 1000 to less than grid_nm",
            ));
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_finer_grid_is_off_by_default_and_must_be_finer_than_the_grid() {
        assert_eq!(AutorouteConfig::default().refine_grid_nm, 0);
        let c = AutorouteConfig::parse("refine_grid_nm = 125000\n").unwrap();
        assert_eq!((c.grid_nm, c.refine_grid_nm), (250_000, 125_000));
        // the grid may come after it in the file
        let c = AutorouteConfig::parse("refine_grid_nm = 500000\ngrid_nm = 1000000\n").unwrap();
        assert_eq!(c.refine_grid_nm, 500_000);
        for text in [
            "refine_grid_nm = 250000\n",
            "refine_grid_nm = 300000\n",
            "refine_grid_nm = 999\n",
            "refine_grid_nm = -1\n",
            "refine_grid_nm = fine\n",
            "refine_grid_nm = 500000\ngrid_nm = 400000\n",
        ] {
            let e = AutorouteConfig::parse(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text}");
            assert!(e.detail.starts_with("line "), "{text}: {}", e.detail);
        }
    }

    #[test]
    fn the_shipped_file_parses_to_the_defaults() {
        let shipped = include_str!("../../../config/autoroute_native.cfg");
        assert_eq!(
            AutorouteConfig::parse(shipped).unwrap(),
            AutorouteConfig::default()
        );
    }

    #[test]
    fn a_line_changes_one_value_and_the_rest_keep_the_default() {
        let c = AutorouteConfig::parse(
            "# note\ngrid_nm = 500000\n\norder = critical\ncritical_nets = A, B,,C\n",
        )
        .unwrap();
        assert_eq!(c.grid_nm, 500_000);
        assert_eq!(c.order, NetOrder::Critical);
        assert_eq!(c.critical_nets, ["A", "B", "C"]);
        assert_eq!(c.via_penalty_nm, AutorouteConfig::default().via_penalty_nm);
        assert_eq!(c.order.word(), "critical");
    }

    #[test]
    fn the_snap_distance_and_the_pair_via_are_off_by_default_and_are_read_when_written() {
        let d = AutorouteConfig::default();
        assert_eq!(d.via_snap_nm, 0);
        assert!(!d.couple_via);
        let c = AutorouteConfig::parse("via_snap_nm = 150000\ncouple_via = true\n").unwrap();
        assert_eq!(c.via_snap_nm, 150_000);
        assert!(c.couple_via);
        assert_eq!(c.grid_nm, d.grid_nm);
    }

    #[test]
    fn the_weights_and_the_limits_per_net_are_off_by_default_and_are_read_when_written() {
        let d = AutorouteConfig::default();
        assert!(d.net_weight.is_empty() && d.class_weight.is_empty());
        assert!(d.net_max_expansions.is_empty());
        assert_eq!((d.max_expansions_per_net, d.couple_layers_max), (0, 1));
        let c = AutorouteConfig::parse(
            "net_weight.CLK = 300\nnet_weight.GND=50\nnet_class_weight.Power = 200\nmax_expansions_per_net = 5000\nnet_max_expansions.CLK = 900\ncouple_layers_max = 3\n",
        )
        .unwrap();
        assert_eq!(c.net_weight.get("CLK"), Some(&300));
        assert_eq!(c.net_weight.get("GND"), Some(&50));
        assert_eq!(c.class_weight.get("Power"), Some(&200));
        assert_eq!(c.max_expansions_per_net, 5000);
        assert_eq!(c.net_max_expansions.get("CLK"), Some(&900));
        assert_eq!(c.couple_layers_max, 3);
        assert_eq!(c.grid_nm, d.grid_nm);
    }

    #[test]
    fn a_weight_or_a_limit_per_net_out_of_range_or_without_a_name_is_refused() {
        for text in [
            "net_weight.CLK = 0\n",
            "net_weight.CLK = 10001\n",
            "net_weight. = 100\n",
            "net_weight.CLK = heavy\n",
            "net_weight.CLK = 100\nnet_weight.CLK = 200\n",
            "net_class_weight.Power = -5\n",
            "net_max_expansions.CLK = 0\n",
            "max_expansions_per_net = -1\n",
            "couple_layers_max = 0\n",
            "couple_layers_max = 9\n",
            "net_weights.CLK = 100\n",
        ] {
            let e = AutorouteConfig::parse(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text}");
            assert!(e.detail.starts_with("line "), "{text}: {}", e.detail);
        }
    }

    #[test]
    fn unknown_keys_repeated_keys_and_values_out_of_range_are_refused() {
        for text in [
            "grid = 5\n",
            "grid_nm = 250000\ngrid_nm = 300000\n",
            "grid_nm = 999\n",
            "grid_nm = 5000001\n",
            "grid_nm = wide\n",
            "order = random\n",
            "diagonal = yes\n",
            "wrong_way_percent = 1001\n",
            "max_expansions_per_search = 0\n",
            "max_ripup_iterations = -1\n",
            "rescue_rips = 1001\n",
            "rescue_passes = 65\n",
            "rescue_max_expansions = -1\n",
            "rescue_search_expansions = 0\n",
            "terminal_candidates = 65\n",
            "terminal_radius_cells = 65\n",
            "via_in_pad = 1\n",
            "via_snap_nm = -1\n",
            "via_snap_nm = 5000001\n",
            "via_snap_nm = near\n",
            "couple_via = 1\n",
            "just words\n",
        ] {
            let e = AutorouteConfig::parse(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text}");
            assert!(e.detail.starts_with("line "), "{text}: {}", e.detail);
        }
        assert!(AutorouteConfig::parse(&"#".repeat(MAX_CONFIG_BYTES + 1)).is_err());
    }
}
