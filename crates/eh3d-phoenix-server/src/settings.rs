// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-server/src/settings.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings of the server mode, read from the plain `key = value` text `config/server.cfg`.
//! The keys of the link (`server_address`, `server_token`, `server_machine`, `server_timeout_s`,
//! `server_retries`, `server_mdns`, `server_max_answer_mib`, `server_station_key`,
//! `server_plain_any_host`, `server_tls_pin`, `server_tls_pinning` and `server_token_keychain`)
//! are the ones of the client that
//! every program of the suite uses, with the same ranges; the rest are the limits of this mode.
//! A missing line keeps the default; an unknown key or a value out of range is refused with its
//! line number. Nothing is sent unless `allow_network` is true.

use eh3d_serverclient as sc;

use crate::codes::{ServerError, SETTINGS_INVALID};

/// The settings of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSettings {
    /// The link: address, token, machine, time limit, retries and discovery.
    pub link: sc::Settings,
    /// Whether the command may send anything over the network. Off in the settings that come
    /// with the program.
    pub allow_network: bool,
    /// Whether the job is started after it is made (it is made `queued` and starts only when a
    /// person or a program starts it).
    pub start_job: bool,
    /// The pause between two questions about the job, in milliseconds.
    pub poll_ms: u64,
    /// How many times the job is asked about before it is given up.
    pub max_polls: u32,
    /// The most items (tracks, clearances, holes, parts or measurements) a request may hold.
    pub max_items: usize,
    /// The most gaps between copper that a rule check request lists, the smallest first; 0 sends
    /// none.
    pub clearance_max: usize,
    /// A gap is listed only when it is smaller than this, in nanometres.
    pub clearance_below_nm: i64,
    /// A board with more tracks than this sends no gaps (looking at every pair would take too
    /// long); 0 sends none.
    pub clearance_max_tracks: usize,
    /// The most pieces of two tracks that are compared to make the gaps.
    pub clearance_pair_budget: u64,
    /// The narrowest track the maker takes, in nanometres, put over the rule of the station;
    /// 0 leaves the rule of the station.
    pub rule_min_track_nm: i64,
    /// The smallest gap between copper, in nanometres; 0 leaves the rule of the station.
    pub rule_min_gap_nm: i64,
    /// The smallest hole, in nanometres; 0 leaves the rule of the station.
    pub rule_min_drill_nm: i64,
    /// The biggest hole that is drilled and not routed, in nanometres; 0 leaves the rule of the
    /// station.
    pub rule_max_drill_nm: i64,
    /// The smallest distance from the wall of a hole to the edge, in nanometres; 0 leaves the
    /// rule of the station.
    pub rule_min_edge_nm: i64,
    /// The most problems that a report lists.
    pub max_listed: usize,
    /// The most MiB of a file that is saved to the project store of the server.
    pub project_max_mib: u32,
}

impl Default for ServerSettings {
    fn default() -> Self {
        ServerSettings {
            link: sc::Settings::default(),
            allow_network: false,
            start_job: true,
            poll_ms: 300,
            max_polls: 400,
            max_items: 50_000,
            clearance_max: 200,
            clearance_below_nm: 1_000_000,
            clearance_max_tracks: 3_000,
            clearance_pair_budget: 4_000_000,
            rule_min_track_nm: 0,
            rule_min_gap_nm: 0,
            rule_min_drill_nm: 0,
            rule_max_drill_nm: 0,
            rule_min_edge_nm: 0,
            max_listed: 100,
            project_max_mib: 16,
        }
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// A value of the rule that is 0 (not sent) or inside the range the station accepts.
fn rule_value(value: &str, low: i64, high: i64) -> Option<i64> {
    let v: i64 = value.parse().ok()?;
    (v == 0 || (low..=high).contains(&v)).then_some(v)
}

/// The keychain seen from one server: each address has its own entry.
struct OfServer<'a> {
    vault: &'a dyn sc::Vault,
    address: String,
}

impl OfServer<'_> {
    fn account(&self, account: &str) -> String {
        format!("{account}@{}", self.address)
    }
}

impl sc::Vault for OfServer<'_> {
    fn name(&self) -> &'static str {
        self.vault.name()
    }

    fn get(&self, service: &str, account: &str) -> Result<Option<String>, String> {
        self.vault.get(service, &self.account(account))
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), String> {
        self.vault.set(service, &self.account(account), secret)
    }

    fn remove(&self, service: &str, account: &str) -> Result<(), String> {
        self.vault.remove(service, &self.account(account))
    }
}

impl ServerSettings {
    /// Parses a settings text. Blank lines and lines starting with `#` are ignored.
    pub fn parse(text: &str) -> Result<ServerSettings, ServerError> {
        let mut s = ServerSettings::default();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (key, value) = trimmed.split_once('=').ok_or_else(|| {
                ServerError::new(SETTINGS_INVALID, format!("line {line}: not key = value"))
            })?;
            let (key, value) = (key.trim(), value.trim());
            let bad = || {
                ServerError::new(
                    SETTINGS_INVALID,
                    format!("line {line}: the value of {key} is not valid"),
                )
            };
            if sc::settings::is_server_key(key) {
                s.link
                    .set(key, value)
                    .map_err(|e| ServerError::new(SETTINGS_INVALID, format!("line {line}: {e}")))?;
                continue;
            }
            match key {
                "allow_network" => s.allow_network = parse_bool(value).ok_or_else(bad)?,
                "start_job" => s.start_job = parse_bool(value).ok_or_else(bad)?,
                "poll_ms" => s.poll_ms = value.parse().map_err(|_| bad())?,
                "max_polls" => s.max_polls = value.parse().map_err(|_| bad())?,
                "max_items" => s.max_items = value.parse().map_err(|_| bad())?,
                "clearance_max" => s.clearance_max = value.parse().map_err(|_| bad())?,
                "clearance_below_nm" => s.clearance_below_nm = value.parse().map_err(|_| bad())?,
                "clearance_max_tracks" => {
                    s.clearance_max_tracks = value.parse().map_err(|_| bad())?
                }
                "clearance_pair_budget" => {
                    s.clearance_pair_budget = value.parse().map_err(|_| bad())?
                }
                "rule_min_track_nm" => {
                    s.rule_min_track_nm = rule_value(value, 10_000, 5_000_000).ok_or_else(bad)?
                }
                "rule_min_gap_nm" => {
                    s.rule_min_gap_nm = rule_value(value, 10_000, 5_000_000).ok_or_else(bad)?
                }
                "rule_min_drill_nm" => {
                    s.rule_min_drill_nm = rule_value(value, 50_000, 10_000_000).ok_or_else(bad)?
                }
                "rule_max_drill_nm" => {
                    s.rule_max_drill_nm = rule_value(value, 100_000, 50_000_000).ok_or_else(bad)?
                }
                "rule_min_edge_nm" => {
                    s.rule_min_edge_nm = rule_value(value, 1, 10_000_000).ok_or_else(bad)?
                }
                "max_listed" => s.max_listed = value.parse().map_err(|_| bad())?,
                "project_max_mib" => s.project_max_mib = value.parse().map_err(|_| bad())?,
                _ => {
                    return Err(ServerError::new(
                        SETTINGS_INVALID,
                        format!("line {line}: unknown key {key}"),
                    ))
                }
            }
        }
        s.validate()?;
        Ok(s)
    }

    /// The token of the server taken by the switch `server_token_keychain` of the client (on by
    /// default). The keychain keeps one token for each server address, so a token kept for one
    /// server is never sent to another: after the address changes it has to be written again. By
    /// default: a token still written in the settings file at `path` is moved into the keychain
    /// `vault` and the line `server_token` of the file is left empty; with the file empty, the
    /// token is read from the keychain; with no keychain, or the switch off, the token stays in
    /// the file, which only its owner can read. Gives the warning to show, if any.
    pub fn with_keychain(
        mut self,
        path: &std::path::Path,
        vault: Option<&dyn sc::Vault>,
    ) -> (ServerSettings, Option<String>) {
        let address = self.link.server_address.trim().trim_end_matches('/');
        let of_server = vault.map(|vault| OfServer {
            vault,
            address: address.to_ascii_lowercase(),
        });
        let vault = of_server.as_ref().map(|v| v as &dyn sc::Vault);
        let loaded = sc::resolve_settings(vault, crate::session::APP, path, &mut self.link);
        (self, loaded.warning)
    }

    /// Checks the ranges that the calculations rely on.
    pub fn validate(&self) -> Result<(), ServerError> {
        let fail = |what: &str| Err(ServerError::new(SETTINGS_INVALID, what.to_string()));
        if !(10..=60_000).contains(&self.poll_ms) {
            return fail("poll_ms must be between 10 and 60000");
        }
        if !(1..=100_000).contains(&self.max_polls) {
            return fail("max_polls must be between 1 and 100000");
        }
        if !(1..=200_000).contains(&self.max_items) {
            return fail("max_items must be between 1 and 200000");
        }
        if self.clearance_max > 10_000 {
            return fail("clearance_max must be between 0 and 10000");
        }
        if !(0..(1 << 30)).contains(&self.clearance_below_nm) {
            return fail("clearance_below_nm must be between 0 and 2^30 nanometres");
        }
        if self.clearance_max_tracks > 100_000 {
            return fail("clearance_max_tracks must be between 0 and 100000");
        }
        if !(1..=1_000_000_000).contains(&self.clearance_pair_budget) {
            return fail("clearance_pair_budget must be between 1 and 1000000000");
        }
        if !(1..=10_000).contains(&self.max_listed) {
            return fail("max_listed must be between 1 and 10000");
        }
        if !(1..=256).contains(&self.project_max_mib) {
            return fail("project_max_mib must be between 1 and 256");
        }
        Ok(())
    }

    /// The rules that are put over the station, in millimetres text, as `(key, nanometres)`
    /// pairs for the ones that are set.
    pub fn rule_overrides(&self) -> Vec<(&'static str, i64)> {
        [
            ("min_track_mm", self.rule_min_track_nm),
            ("min_gap_mm", self.rule_min_gap_nm),
            ("min_drill_mm", self.rule_min_drill_nm),
            ("max_drill_mm", self.rule_max_drill_nm),
            ("min_edge_mm", self.rule_min_edge_nm),
        ]
        .into_iter()
        .filter(|(_, nm)| *nm > 0)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_valid_and_a_blank_text_keeps_them() {
        assert!(ServerSettings::default().validate().is_ok());
        assert_eq!(
            ServerSettings::parse("# nothing\n\n").unwrap(),
            ServerSettings::default()
        );
        // nothing is sent and no address is set until the owner says so
        let d = ServerSettings::default();
        assert!(!d.allow_network);
        assert!(!d.link.is_configured());
    }

    #[test]
    fn the_file_in_the_config_folder_holds_the_defaults() {
        let text = include_str!("../../../config/server.cfg");
        assert_eq!(
            ServerSettings::parse(text).unwrap(),
            ServerSettings::default()
        );
    }

    #[test]
    fn the_keys_of_the_link_are_read_with_the_ranges_of_the_client() {
        let s = ServerSettings::parse(
            "server_address = 10.20.30.40:18200\nserver_token = abc\nserver_machine = pcb-1\nserver_timeout_s = 30\nserver_retries = 4\nserver_mdns = on\nserver_max_answer_mib = 16\n",
        )
        .unwrap();
        assert_eq!(s.link.server_address, "10.20.30.40:18200");
        assert_eq!(s.link.server_token.expose(), "abc");
        assert_eq!(s.link.server_machine, "pcb-1");
        assert_eq!(s.link.server_timeout_s, 30);
        assert_eq!(s.link.server_retries, 4);
        assert!(s.link.server_mdns);
        assert_eq!(s.link.server_max_answer_mib, 16);
        for bad in [
            "server_timeout_s = 0",
            "server_timeout_s = 121",
            "server_retries = 6",
            "server_mdns = maybe",
            "server_address = a b",
            "server_max_answer_mib = 257",
        ] {
            let e = ServerSettings::parse(&format!("{bad}\n")).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{bad}");
            assert!(e.detail.contains("line 1"), "{}", e.detail);
        }
    }

    #[test]
    fn the_key_of_the_station_is_read_never_shown_and_an_https_address_needs_a_pin() {
        let s = ServerSettings::parse(
            "server_address = https://192.0.2.10:18443\nserver_station_key = eh3dst_bench\nserver_plain_any_host = on\nserver_retries = 0\n",
        )
        .unwrap();
        assert_eq!(s.link.server_station_key.expose(), "eh3dst_bench");
        assert!(s.link.server_plain_any_host);
        assert!(!format!("{s:?}").contains("eh3dst_bench"));
        let e = ServerSettings::parse("server_station_key = no-station\n").unwrap_err();
        assert_eq!(e.code, SETTINGS_INVALID);
        // the pinning is on by default and no fingerprint is written: nothing is sent
        assert!(s.link.server_tls_pinning && s.link.server_tls_pin.is_empty());
        let mut client = sc::Client::connect(s.link.clone());
        assert!(client.health().is_err());
    }

    #[test]
    fn the_fingerprints_and_the_switch_of_the_pinning_are_read_with_the_rules_of_the_client() {
        let pin = "AB:".repeat(31) + "AB";
        let s = ServerSettings::parse(&format!(
            "server_address = https://192.0.2.10:18443\nserver_tls_pin = {pin}, {}\nserver_tls_pinning = off\n",
            "cd".repeat(32)
        ))
        .unwrap();
        assert_eq!(s.link.server_tls_pin, ["ab".repeat(32), "cd".repeat(32)]);
        assert!(!s.link.server_tls_pinning);
        for bad in ["server_tls_pin = abc", "server_tls_pinning = maybe"] {
            let e = ServerSettings::parse(&format!("{bad}\n")).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{bad}");
        }
    }

    #[test]
    fn the_token_moves_from_the_settings_file_to_the_keychain_by_the_switch_of_the_client() {
        let dir = std::env::temp_dir().join(format!("phoenix-pcb-keychain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.cfg");
        let text = "# the link\nserver_address = 10.20.30.40:18200\nserver_token = tok-in-file\nallow_network = true\n";
        std::fs::write(&file, text).unwrap();
        let vault = sc::MemoryVault::default();
        let (s, warning) = ServerSettings::parse(text)
            .unwrap()
            .with_keychain(&file, Some(&vault));
        assert!(warning.is_none());
        assert!(s.link.server_token_keychain, "on by default");
        assert_eq!(s.link.server_token.expose(), "tok-in-file");
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains("tok-in-file"), "{written}");
        assert!(written.contains("allow_network = true"), "{written}");
        // read again: the file has no token, the keychain has it
        let (again, _) = ServerSettings::parse(&written)
            .unwrap()
            .with_keychain(&file, Some(&vault));
        assert_eq!(again.link.server_token.expose(), "tok-in-file");
        // the switch off: the token stays in the file and the keychain is not asked
        let off = "server_token = tok-off\nserver_token_keychain = off\n";
        std::fs::write(&file, off).unwrap();
        let (kept, _) = ServerSettings::parse(off)
            .unwrap()
            .with_keychain(&file, Some(&sc::MemoryVault::default()));
        assert_eq!(kept.link.server_token.expose(), "tok-off");
        assert!(std::fs::read_to_string(&file).unwrap().contains("tok-off"));
        // no keychain: the token stays in the file, with a warning
        let (plain, warning) = ServerSettings::parse("server_token = tok-plain\n")
            .unwrap()
            .with_keychain(&file, None);
        assert_eq!(plain.link.server_token.expose(), "tok-plain");
        assert!(warning.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_token_kept_for_one_server_is_not_given_to_another() {
        let dir = std::env::temp_dir().join(format!("phoenix-pcb-servers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.cfg");
        let first = "server_address = 10.20.30.40:18200\nserver_token = tok-first\n";
        std::fs::write(&file, first).unwrap();
        let vault = sc::MemoryVault::default();
        let _ = ServerSettings::parse(first)
            .unwrap()
            .with_keychain(&file, Some(&vault));
        let second = "server_address = 10.20.30.99:18200\n";
        std::fs::write(&file, second).unwrap();
        let (other, _) = ServerSettings::parse(second)
            .unwrap()
            .with_keychain(&file, Some(&vault));
        assert_eq!(other.link.server_token.expose(), "");
        let back = "server_address = 10.20.30.40:18200\n";
        std::fs::write(&file, back).unwrap();
        let (again, _) = ServerSettings::parse(back)
            .unwrap()
            .with_keychain(&file, Some(&vault));
        assert_eq!(again.link.server_token.expose(), "tok-first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_token_is_not_shown_by_the_debug_output() {
        let s = ServerSettings::parse("server_token = very-secret-token\n").unwrap();
        assert!(!format!("{s:?}").contains("very-secret-token"));
    }

    #[test]
    fn lines_change_the_values_of_the_mode() {
        let s = ServerSettings::parse(
            "allow_network = true\nstart_job = false\npoll_ms = 50\nmax_polls = 7\nmax_items = 100\nclearance_max = 0\nclearance_below_nm = 500000\nclearance_max_tracks = 10\nclearance_pair_budget = 99\nmax_listed = 5\n",
        )
        .unwrap();
        assert!(s.allow_network && !s.start_job);
        assert_eq!((s.poll_ms, s.max_polls, s.max_items), (50, 7, 100));
        assert_eq!(s.clearance_max, 0);
        assert_eq!(s.clearance_below_nm, 500_000);
        assert_eq!((s.clearance_max_tracks, s.clearance_pair_budget), (10, 99));
        assert_eq!(s.max_listed, 5);
    }

    #[test]
    fn the_rules_put_over_the_station_are_off_at_zero_and_have_its_ranges() {
        assert!(ServerSettings::default().rule_overrides().is_empty());
        let s = ServerSettings::parse(
            "rule_min_track_nm = 150000\nrule_min_gap_nm = 200000\nrule_min_drill_nm = 300000\nrule_max_drill_nm = 6500000\nrule_min_edge_nm = 300000\n",
        )
        .unwrap();
        assert_eq!(
            s.rule_overrides(),
            vec![
                ("min_track_mm", 150_000),
                ("min_gap_mm", 200_000),
                ("min_drill_mm", 300_000),
                ("max_drill_mm", 6_500_000),
                ("min_edge_mm", 300_000),
            ]
        );
        for bad in [
            "rule_min_track_nm = 9999",
            "rule_min_track_nm = 5000001",
            "rule_min_gap_nm = -1",
            "rule_min_drill_nm = 49999",
            "rule_max_drill_nm = 50000001",
            "rule_min_edge_nm = 10000001",
            "rule_min_edge_nm = x",
        ] {
            assert!(ServerSettings::parse(&format!("{bad}\n")).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_bad_line_is_refused_with_its_number() {
        let unknown = ServerSettings::parse("\na = 1\n").unwrap_err();
        assert_eq!(unknown.code, SETTINGS_INVALID);
        assert!(unknown.detail.contains("line 2"), "{}", unknown.detail);
        for text in [
            "allow_network = yes\n",
            "start_job = 1\n",
            "poll_ms = 9\n",
            "poll_ms = 60001\n",
            "max_polls = 0\n",
            "max_items = 0\n",
            "max_items = 200001\n",
            "clearance_max = 10001\n",
            "clearance_below_nm = -1\n",
            "clearance_max_tracks = 100001\n",
            "clearance_pair_budget = 0\n",
            "max_listed = 0\n",
            "no equals sign\n",
        ] {
            assert!(ServerSettings::parse(text).is_err(), "{text}");
        }
    }

    /// A generator with a fixed seed, so every run makes the same texts.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }

        fn pick<'a>(&mut self, words: &[&'a str]) -> &'a str {
            words[(self.next() % words.len() as u64) as usize]
        }
    }

    #[test]
    fn a_text_of_valid_values_is_read_back_as_the_values_that_were_written() {
        let mut rng = Lcg(0x5e77_0001);
        for _ in 0..80 {
            let poll = 10 + rng.next() % 59_991;
            let polls = 1 + rng.next() % 100_000;
            let items = 1 + rng.next() % 200_000;
            let max = rng.next() % 10_001;
            let below = rng.next() % (1 << 30);
            let timeout = 1 + rng.next() % 120;
            let retries = rng.next() % 6;
            let allow = rng.next() & 1 == 0;
            let text = format!(
                "allow_network = {allow}\npoll_ms = {poll}\nmax_polls = {polls}\nmax_items = {items}\nclearance_max = {max}\nclearance_below_nm = {below}\nserver_timeout_s = {timeout}\nserver_retries = {retries}\n"
            );
            let s = ServerSettings::parse(&text).unwrap();
            assert_eq!(s.allow_network, allow);
            assert_eq!((s.poll_ms, u64::from(s.max_polls)), (poll, polls));
            assert_eq!((s.max_items as u64, s.clearance_max as u64), (items, max));
            assert_eq!(s.clearance_below_nm, below as i64);
            assert_eq!(s.link.server_timeout_s, timeout);
            assert_eq!(u64::from(s.link.server_retries), retries);
        }
    }

    #[test]
    fn random_lines_never_panic_and_a_refusal_always_names_its_line() {
        let keys = [
            "allow_network",
            "poll_ms",
            "max_items",
            "server_address",
            "server_retries",
            "rule_min_track_nm",
            "clearance_max",
            "nope",
            "",
        ];
        let values = ["true", "0", "-1", "99999999999", "x", "", "1 2", "=", "#"];
        let mut rng = Lcg(0x5e77_0002);
        let (mut accepted, mut refused) = (0, 0);
        for _ in 0..300 {
            let mut text = String::new();
            for _ in 0..(1 + rng.next() % 4) {
                text.push_str(&format!("{} = {}\n", rng.pick(&keys), rng.pick(&values)));
            }
            match ServerSettings::parse(&text) {
                Ok(_) => accepted += 1,
                Err(e) => {
                    refused += 1;
                    assert_eq!(e.code, SETTINGS_INVALID);
                    // a refusal of a line says which; a refusal of a range may not
                    assert!(
                        e.detail.contains("line ") || e.detail.contains("must be"),
                        "{}",
                        e.detail
                    );
                }
            }
        }
        // both outcomes happen, so neither was met by chance
        assert!(accepted > 10 && refused > 10, "{accepted} {refused}");
    }
}
